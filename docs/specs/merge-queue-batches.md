# Merge queue batches

**Status:** proposed, for review before building · **Part of:** [merge queue](merge-queue.md) · **Builds on:** [Kojo](kojo.md), [default merge-queue pipeline](merge-queue-pipeline.md), [run fan-out](run-fan-out.md), [pipeline metrics](pipeline-metrics.md) · **Agrees with:** [merge queue across machines](merge-queue-machines.md) (proposed on `merge-queue-one-machine`: `lands`, a stage's `on`) · **Mockup:** [`references/mockups/merge-queue-batches.html`](../../references/mockups/merge-queue-batches.html)

The queue merges every waiting entry, in order, into one **candidate** on top of main, each with its own merge commit, and tests the tip once. If it passes, main moves to the tip and every task lands. If it fails because of the batch, the queue searches the chain of merge commits by halves: a half that passes lands at once, and the search goes on in the half that fails, down to the one task that breaks. That task goes back to the Shelf with the reason and the rest land.

![The Merge queue tab: a batch of 8 under one test, three entries waiting for the next batch](merge-queue-batches.png)

## Contents

[1. Why](#1-why) · 2. [How others do it](#2-how-others-do-it) · 3. [A batch in Kojo](#3-a-batch-in-kojo) · 4. [Building the candidate](#4-building-the-candidate) · 5. [The test, main's failures and the judge](#5-the-test-mains-failures-and-the-judge) · 6. [The search](#6-the-search) · 7. [Joining, take out, needs you](#7-joining-take-out-needs-you) · 8. [Several tests at once](#8-several-tests-at-once) · 9. [What you see](#9-what-you-see) · 10. [Restarts](#10-restarts) · 11. [How it's built](#11-how-its-built) · 12. [Cost and open questions](#12-cost-and-open-questions) · 13. [Tests](#13-tests) · 14. [Rejected, and later](#14-rejected-and-later) · 15. [Glossary](#15-glossary)

## 1. Why

Measured on Kanna Staging's `kanna.db`, this repo, 1 to 15 Dec 2026: 34 entries, a test stage of 33 minutes on average (20 to 101), a judge of 5. An entry waited 85 minutes on average and up to 4 h 15 m; 17 tasks in line are about 11 hours.

| Of 34 entries | Count |
|---|---|
| test stage failed, and the judge said none of it was the branch's | 32 of 33 |
| handed back for what the tests found | 0 |
| conflicted with main: resolved by the queue, handed back by the resolver | 4, 1 |

Almost no entry breaks the tests, so one test for 8 entries passes almost every time. 17 tasks become batches of 8, 8 and 1: about 2 hours.

## 2. How others do it

| System | What it does | Kanna takes |
|---|---|---|
| [bors-ng](https://github.com/bors-ng/bors-ng/blob/master/README.md) | One batch runs while the next gathers. A failed batch is [split in two](https://github.com/bors-ng/bors-ng/blob/master/lib/worker/batcher/divider.ex) and both halves queued; a batch of one that fails goes back to its author. `max_batch_size` | the gathering batch, the cap, the halving |
| [Homu rollups](https://forge.rust-lang.org/release/rollups.html) (rust-lang) | A person collects approved PRs into a rollup; each keeps its own `Rollup merge of #N` commit. A PR that conflicts is left out. A failed rollup is searched by hand | a merge commit per task inside the batch; a conflicting entry left for the next |
| [GitLab merge trains](https://docs.gitlab.com/ci/pipelines/merge_trains/) | Each MR is tested on the result of those ahead. A failing MR is removed and the pipelines behind it start again | every tested commit is main plus the entries ahead, so what passes can land as it is |
| [Zuul](https://zuul-ci.org/docs/zuul/latest/gating.html) | Tests a chain of changes at once assuming each passes; changes behind a failure are retested without it | the chain; entries behind the culprit merge again without it |
| [GitHub merge queue](https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/configuring-pull-request-merges/managing-a-merge-queue) | Maximum group size, build concurrency; a failing PR is removed and the branch rebuilt for those behind. No search | the group size as the owner's setting |
| [Mergify](https://docs.mergify.com/merge-queue/batches) | Splits a failed batch, testing `[1,2]` and `[1,2,3]` side by side when it has the checks to spare | prefixes as the halves; more than one at once ([8](#8-several-tests-at-once)) |
| [Chromium CQ](https://chromium.googlesource.com/chromium/src/+/main/docs/infra/cq.md) | Reruns a failing suite without the change; a failure that also fails there is ignored | main's failures at the batch's base, given to the judge ([5](#5-the-test-mains-failures-and-the-judge)) |

Group testing gives the size: with a share p of entries bad, the best batch is about 1/√p ([Dorfman](https://arxiv.org/abs/0710.5495)), and one bad entry among n is found in ⌈log₂ n⌉ more tests ([binary splitting](https://arxiv.org/abs/1902.06002)). At p of 1 to 3%, that is 6 to 10.

## 3. A batch in Kojo

The project's `merge-queue.kojo` says how many entries share a test and which stages run for each entry. This repo's file:

```
batch   = 8
merge   = run git merge --no-ff -m "$KANNA_MERGE_MESSAGE" "$KANNA_MERGE_HEAD" each entry label "merging"
resolve = agent prompt merge-resolve verdict each entry label "resolving conflicts"
test    = run scripts/merge-test.sh label "testing"
judge   = agent prompt merge-judge verdict label "judging a failure"
merge   -[pass]-> test
merge   -[fail]-> resolve
resolve -[pass]-> test
test    -[pass]-> done
test    -[fail]-> judge
judge   -[pass]-> done
```

- **`batch = N`** (merge-queue pipelines only, 1 to 32): a run takes up to N entries. Without the line a run takes one entry, as today, and nothing below applies.
- **`each entry`** on a stage: it runs once for each of the batch's entries, in queue order, in the run's worktree, with that entry's `KANNA_MERGE_HEAD` and `KANNA_MERGE_MESSAGE`. `each STAGE.KEY` runs its instances side by side in worktrees of their own ([run fan-out](run-fan-out.md)); these run one after another in one worktree, since each merge stands on the one before.
- **Arrows between `each entry` stages** are followed for one entry. An arrow from one to a stage without `each entry` means that entry is in the candidate: the run goes to the next entry, and takes the arrow after the last.
- **The other stages** run once for the candidate, with `KANNA_MERGE_BASE` (main as the batch found it) and `KANNA_MERGE_ENTRIES`, a file listing each entry's task, branch, head and merge commit.
- **Checked:** with `batch`, at least one stage has `each entry`, and no arrow leads from a candidate stage to an `each entry` stage.
- **Machines:** `lands` and each stage's `on` are [merge queue across machines](merge-queue-machines.md)'s and mean the same here: `each entry` stages run where the queue lands, and the candidate's stages run where their `on` says. `batch = 8, 2 at once` is [8](#8-several-tests-at-once).

## 4. Building the candidate

A batch is the entries waiting when the queue is free, oldest first, up to N. The run starts on `queue/batch-ID` at main's head M0 and takes each entry through the `each entry` stages. A clean merge is one commit; a resolved conflict is that entry's merge commit, as [today](merge-queue-pipeline.md#5-what-a-resolution-lands). The chain's first-parent history is what main gets, so Stats and `Fixes:` trailers still find each task's landing.

An entry that conflicts (git's `merge-tree` against M0 says with what):

| It conflicts with | The pipeline's resolver passes | It fails, or the pipeline has none |
|---|---|---|
| main at M0 | in the candidate, `resolved` | handed back, as today |
| only entries ahead of it in the batch | in the candidate, `resolved` | dropped to the next batch, first in line; no message. There it merges onto a main that holds those entries, and the row above applies |

An entry that leaves the batch has its merge undone (the worktree reset to the candidate before it), and the run goes on with the next. A batch left with no entries ends.

## 5. The test, main's failures and the judge

The candidate's stages run once on the tip. A pass lands everything: main fast-forwards to the tip, and each task is Done.

**Every test is recorded by commit:** the commit, the stage, its verdict, its failure lines ([Kojo §4](kojo.md#4-arrows), the lines `progress` compares) and its log. Main at M0 is almost always a commit the queue tested, since the last candidate landed there, so main's failures are known without a test. When M0 has no record (the first batch, a merge by hand, a pull) and the candidate fails, the queue first runs the same stage at M0, labelled `testing main`.

When the candidate's test fails, the pipeline's arrow decides, here the judge. Its prompt lists the entries, the lines failing on the candidate, those failing at M0 too, and the new ones, with both logs. It reports `pass` when no failure is the batch's, and everything lands; `fail` starts the search. A failure no task caused is on main's list, so the judge passes it and nothing is searched.

![The judge at work on a batch: one new failure, four that fail on main too](merge-queue-batches-judging.png)

## 6. The search

Each commit of the chain is main plus the entries up to it, so testing "the first 4" is checking out the 4th merge commit and running the candidate's stages there. The pipeline is the oracle at every step: the test, and on a failure the judge, which also gets the answer that failed the batch. A prefix that passes lands at once. The queue halves the entries between the last prefix that passed and the first that failed until they are neighbours; the entry between them is the one.

```mermaid
flowchart TD
    A["test all 8: fails, the judge says it's the batch's<br/>it is one of 1 to 8"] --> B["test the first 4: passes<br/>1 to 4 land, main moves · it is one of 5 to 8"]
    B --> C["test the first 6: fails<br/>it is 5 or 6"]
    C --> D["test the first 5: passes<br/>5 lands · it is 6"]
    D --> E["6 goes back to the Shelf with the reason"]
    D --> F["7 and 8 head the next batch,<br/>merged again without 6, with the entries that joined"]
```

Four tests settle the batch of 8 and a fifth lands the rest; one at a time, 8 entries are 8 tests. A second bad entry behind the first is found by the next batch's search.

![The search under way: the first 4 landed, the first 6 under test](merge-queue-batches-search.png)

![The one that breaks is back on the Shelf, the 5th landed, and the 7th and 8th head the next batch](merge-queue-batches-found.png)

## 7. Joining, take out, needs you

- **A task merged while a batch runs** waits for the next batch, in line. The candidate under test doesn't change.
- **Take out** of an entry in the batch stops the test: the entries ahead of it keep their merges, those behind merge again, and the test starts over. Take out of a waiting entry changes nothing else.
- **A stage that needs you** pauses the batch, as it pauses an entry [today](merge-queue.md#41-an-entry-that-needs-you).
- **Main moving under the batch** (a merge by hand) rebuilds the candidate on the new main, up to 3 times.
- **A stacked task** is still refused until its base lands.

## 8. Several tests at once

`batch = 8, 2 at once` lets two commits be under test together, each on a different machine among those the test stage's `on` names, each in that machine's warm queue worktree. Two tests on one machine are never worth it: on 3 Dec a test stage beside task builds took 26 m 38 s against its usual 5, and timing tests failed.

| When | The spare machine tests | Worth it |
|---|---|---|
| a search is under way | a second prefix, so each round cuts the suspects to a third | always: a round is 30 minutes, and 8 entries take 2 rounds where one machine takes 3 |
| a batch is under test and entries wait | the next batch, merged on top of this candidate; kept only if this one passes whole | while batches nearly always pass, as measured; pointless when they often fail |

It needs [merge queue across machines](merge-queue-machines.md) and is built after it. `2 at once` with a test stage that can reach one machine is refused by `kanna pipeline check`.

## 9. What you see

- **Merge queue tab:** the batch is one group: its state, the chain with each entry's place, the tests so far, then its entries. Under it the next batch's entries, then Recent, where each entry says which batch it was in. Picking the batch or any of its entries shows the test's terminal; an ended entry shows its batch's output. The tab counts every entry not yet landed or handed back.
- **`kanna task list`, `kanna queue list`:** an entry says `in the batch`, its place and, during a search, how many it could be; `queue list` adds each test of the batch with its commit and verdict.

![kanna task list and kanna queue list during a search](merge-queue-batches-list.png)

- **The task that breaks** gets the queue's message as [today](merge-queue.md#4-failure), with which batch, what landed without it, the judge's answer and the log of the test on its own merge. No other task's agent is told anything.

![The agent of the task that broke the batch, resumed with the queue's message](merge-queue-batches-culprit.png)

- **The planner** hears one Desk news line for each group that lands, and one for the task handed back.
- **Phone:** the Merging group heads with the batch's state; each row says its batch and, in a search, how many it could be.
- **Stats:** a run is a batch. Its row gains tasks, test runs and its outcome by count. Pipelines compares revisions by each task's time from `kanna task merge` to main, and by test runs a task, so the revision that turns batches on reads against the one before. A run's time to land is to its last landing.

| Phone | Stats |
|---|---|
| ![The phone's Merging group during a search](merge-queue-batches-phone.png) | ![Stats: merge-queue runs as batches](merge-queue-batches-stats.png) |

## 10. Restarts

Every decision is read from what is stored: the batch's row, the chain in git, and the tests by commit.

| The daemon restarts while | Then |
|---|---|
| an entry merges or resolves | the run carries on; a resolver's terminal is the keeper's. A merge left half done with no stage running is aborted and that entry's stages run again |
| a test runs, of the candidate, of main or of a prefix | it carries on in the keeper; if the keeper is lost too, it runs again on the same commit |
| between tests of a search | the bounds are read from the tests by commit: the longest prefix that passed, the shortest that failed. No commit is tested twice |
| a prefix lands | landing runs again: a fast-forward to a commit that passed, from a main that is its ancestor, and each task Done once |

## 11. How it's built

- **`kanna-pipe`:** the `batch` line, `each entry`, the checks.
- **`runs.rs`:** `each entry` as a step whose visits run in turn in the run's worktree, `instance` the entry's branch; a search step is a visit of the candidate's stages with `instance` `first-4` and `start` the prefix's commit.
- **`queue.rs`:** a `merge_batches` table (repo, M0, run, state, and a doc with the entries in order, each one's merge commit and how it left) and `queue_tests` (repo, commit, stage, verdict, failure lines, log, when), kept for main's last 30 landings. `merge_queue` rows stay one per task, each naming its batch. The search is a function of the two tables.
- **Prompts:** `merge-judge` for a batch, and for a prefix; the failure message for the task that breaks.
- **Default pipeline:** gains `batch = 8` and `each entry` ([12](#12-cost-and-open-questions)).

## 12. Cost and open questions

- **A new construct in Kojo** (`batch`, `each entry`), a second table, and the queue's hardest state so far. One at a time needed none of it.
- **A failing task hears later:** up to 4 tests after the batch starts, about 2 hours, against about 40 minutes when it's first in line today.
- **A judge at each failing step** while main's tests are flaky: up to 4 sessions for a bad batch. Matching failure lines in the daemon instead would save them and was rejected ([14](#14-rejected-and-later)). Once "The merge queue's tests stop failing on unrelated merges" lands, most steps pass or fail on the exit code alone.
- **Build order:** the language; a batch that lands whole or, on a blamed failure, falls back to one entry at a time; the search; the tests by commit and `testing main`; the tab, CLI, phone and Stats; several at once after the machines spec.

To settle: the size for this repo (8 proposed); whether the default pipeline batches too (proposed: yes); whether this is built before or after [merge queue across machines](merge-queue-machines.md) (proposed: before, on one machine, since it cuts the wait most).

## 13. Tests

e2e `merge_queue_batches`, on the mock repo with `batch = 4` and the mock judge:

1. Four passing entries land on one test, main's first-parent history holding four merge commits with their messages.
2. An entry that joins mid-test waits and is in the next batch.
3. With `known-broken` on main and no record for M0, a failing candidate runs `testing main` once, the judge passes it, and all land; the next batch runs no test of main.
4. A batch whose 3rd entry has `broken`: the first 2 land after one more test, the 3rd is `merge-failed` with the judge's line and the batch in its message, the 4th lands in the next batch; 3 tests in the first run.
5. An entry that conflicts only with one ahead of it and whose resolver fails is first in the next batch; one that conflicts with main is handed back.
6. The daemon restarted during the candidate's test, and again between two search steps: the same outcome, no commit tested twice.
7. Take out of the 2nd entry mid-test: the test restarts on 3 entries.
8. The tab shows the batch, its chain and tests; `kanna queue list --json` has the batch and its tests.

Units: `kanna-pipe` for `batch` and `each entry`; `queue::` for the search's next commit from any set of recorded tests, the conflict table, and landing only recorded passes.

## 14. Rejected, and later

- **Halves tested apart** (the second half on main alone, as bors queues it): what passes isn't what would land, since the second half lands on top of the first. Prefixes are the same halves and each is a commit main can move to.
- **One merge commit for the batch** (bors's `Merge #5 #7 #8`): history and Stats lose which task brought what.
- **`merge entries`, a stage kind** like fan-out's join: it hides the merge command the file shows today, and can't say what a failed resolver does.
- **The batch size in `.kanna/config.json`:** the queue is described in its Kojo.
- **The daemon deciding from failure lines** (a prefix is bad when a blamed line shows; a candidate lands when every line fails on main too): faster, but a test that fails on main for one reason and on the batch for another would pass, and an agent with both logs tells them apart. The lines go to the judge as facts.
- **Testing main for every batch:** a test run each time for what the last candidate already said.
- **Waiting to fill a batch** (GitHub's minimum group size): a test takes 30 minutes, so entries gather without it.
- **Later:** the judge naming a suspect, tested first (Mergify's fail first); a stacked task riding in its base's batch; `git rerere` so a resolution survives a rebuilt chain.

## 15. Glossary

| Term | Meaning |
|---|---|
| **Batch** | The entries one run takes: those waiting when the queue is free, up to `batch` |
| **Candidate** | Main at M0 plus the batch's entries merged in order, one merge commit each; its tip is what is tested |
| **Prefix** | The candidate up to one of its entries: "the first 4" is the 4th merge commit |
| **Search** | Testing prefixes by halves to find the first that fails |
