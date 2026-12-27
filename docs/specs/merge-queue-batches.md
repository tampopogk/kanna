# Merge queue batches

**Status:** built, but for [what's left](#13-cost-and-open-questions) · **Tests:** e2e `merge_queue_batches` and `merge_queue_batches_own_tests`, `queue::batch`, `queue::settle` and `kanna-pipe` units · **Part of:** [merge queue](merge-queue.md) · **Builds on:** [Kojo](kojo.md), [default merge-queue pipeline](merge-queue-pipeline.md), [run fan-out](run-fan-out.md), [pipeline metrics](pipeline-metrics.md) · **Agrees with:** [merge queue across machines](merge-queue-machines.md) (proposed on `merge-queue-one-machine`: `lands`, a stage's `on`) · **Mockup:** [`references/mockups/merge-queue-batches.html`](../../references/mockups/merge-queue-batches.html)

The queue merges every waiting entry, in order, into one **candidate** on top of main, each with its own merge commit, and tests the tip once. If it passes, main moves to the tip and every task lands. If it fails, the project's pipeline says what happens, in Kojo: its judge, an agent, reads the failures and the entries' diffs and can **put an entry back**, so the rest are tested without it; when it can't tell whose failure it is, the pipeline narrows by halves. The task that breaks goes back to the Shelf with the reason, only once a test has passed without it, and the rest land.

![The Merge queue tab: a batch of 8 under one test, three entries waiting for the next batch](merge-queue-batches.png)

## Contents

[1. Why](#1-why) · [2. How others do it](#2-how-others-do-it) · [3. The pipeline](#3-the-pipeline) · [4. Building the candidate](#4-building-the-candidate) · [5. The test and main's failures](#5-the-test-and-mains-failures) · [6. The judge](#6-the-judge) · [7. Settle](#7-settle) · [8. Joining, take out, needs you](#8-joining-take-out-needs-you) · [9. Several tests at once](#9-several-tests-at-once) · [10. What you see](#10-what-you-see) · [11. Restarts](#11-restarts) · [12. How it's built](#12-how-its-built) · [13. Cost and open questions](#13-cost-and-open-questions) · [14. Tests](#14-tests) · [15. Rejected, and later](#15-rejected-and-later) · [16. Glossary](#16-glossary)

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
| [bors-ng](https://github.com/bors-ng/bors-ng/blob/master/README.md) | One batch runs while the next gathers. A failed batch is [split in two](https://github.com/bors-ng/bors-ng/blob/master/lib/worker/batcher/divider.ex) and both halves queued; a batch of one that fails goes back to its author. `max_batch_size` | the gathering batch, the cap, halving as the fallback |
| [Homu rollups](https://forge.rust-lang.org/release/rollups.html) (rust-lang) | A person collects approved PRs into a rollup; each keeps its own `Rollup merge of #N` commit. When one fails, the person reads the logs, takes the offending PR out and makes the rollup again | a merge commit per task; reading the logs to take one entry out, done by the judge |
| [GitLab merge trains](https://docs.gitlab.com/ci/pipelines/merge_trains/) | Each MR is tested on the result of those ahead. A failing MR is removed and the pipelines behind it start again | every tested commit is main plus entries in order, so what passes can land as it is |
| [Zuul](https://zuul-ci.org/docs/zuul/latest/gating.html) | Tests a chain of changes assuming each passes; changes behind a failure are retested without it | the chain; entries behind one put back merge again without it |
| [GitHub merge queue](https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/configuring-pull-request-merges/managing-a-merge-queue) | Maximum group size, build concurrency; a failing PR is removed and the branch rebuilt. No search | the group size as the owner's setting |
| [Mergify](https://docs.mergify.com/merge-queue/batches) | Splits a failed batch, testing `[1,2]` and `[1,2,3]` side by side when it has checks to spare | prefixes as the halves; more than one at once ([9](#9-several-tests-at-once)) |
| [Chromium CQ](https://chromium.googlesource.com/chromium/src/+/main/docs/infra/cq.md) | Reruns a failing suite without the change; a failure that also fails there is ignored | main's failures at the batch's base, given to the judge ([5](#5-the-test-and-mains-failures)) |

None of them has an agent in the loop: a failure is searched blind, or by a person. Group testing gives the size: with a share p of entries bad, the best batch is about 1/√p ([Dorfman](https://arxiv.org/abs/0710.5495)), 6 to 10 at 1 to 3%, and blind halving finds one bad entry among n in ⌈log₂ n⌉ more tests ([binary splitting](https://arxiv.org/abs/1902.06002)).

## 3. The pipeline

Everything a batch does is in the project's `merge-queue.kojo`. This repo's file:

```
batch   = 8
merge   = run git merge --no-ff -m "$KANNA_MERGE_MESSAGE" "$KANNA_MERGE_HEAD" each entry label "merging"
resolve = agent prompt merge-resolve verdict each entry label "resolving conflicts"
test    = run scripts/merge-test.sh label "testing"
judge   = agent prompt merge-judge verdict label "judging a failure"
settle  = settle by halves label "narrowing"

merge   -[pass]-> test
merge   -[fail]-> resolve
resolve -[pass]-> test
test    -[pass]-> settle
test    -[fail]-> judge
judge   -> settle
settle  -[fail, max 5]-> merge
settle  -> done
```

- **`batch = N`** (merge-queue pipelines only, 1 to 32): a run takes up to N entries. Without the line a run takes one entry, as today, and nothing below applies.
- **`each entry`** on a stage: it runs once for each entry of the candidate, in queue order, in the run's worktree, with that entry's `KANNA_MERGE_HEAD` and `KANNA_MERGE_MESSAGE`; an entry whose merge is already in the worktree's history is skipped. `each STAGE.KEY` runs its instances side by side in worktrees of their own ([run fan-out](run-fan-out.md)); these run one after another in one worktree, since each merge stands on the one before. Arrows between `each entry` stages are followed for one entry; an arrow from one to another stage is taken after the last entry.
- **`NAME = settle [by halves]`** (a stage kind, run by the daemon like fan-out's `merge`): takes the verdict of the stage before it as the verdict on the candidate, lands a candidate that passed, and sets up the next one to test ([7](#7-settle)). It passes when the batch is settled and fails while there is more to test, so its `fail` arrow is the loop and that arrow's `max` bounds the tests a batch may spend.
- **The owner's choices:** drop `by halves` and only the judge narrows; drop the judge and halving does it all; drop `settle` and a batch lands whole or, on a failure, its entries run one at a time.
- **Machines:** `lands` and each stage's `on` are [merge queue across machines](merge-queue-machines.md)'s and mean the same here: `each entry` stages and `settle` run where the queue lands, the others where their `on` says.

## 4. Building the candidate

A batch is the entries waiting when the queue is free, oldest first, up to N. An entry that changes what the queue tests with is a batch of one ([12](#12-how-its-built)). The run starts on `queue/batch-ID` at main's head M0. A clean merge is one commit; a resolved conflict is that entry's merge commit, as [today](merge-queue-pipeline.md#5-what-a-resolution-lands). The chain's first-parent history is what main gets, so Stats and `Fixes:` trailers still find each task's landing.

An entry that conflicts (git's `merge-tree` against M0 says with what):

| It conflicts with | The resolver passes | It fails, or the pipeline has none |
|---|---|---|
| main at M0 | in the candidate, `resolved` | handed back, as today |
| only entries ahead of it in the batch | in the candidate, `resolved` | dropped to the next batch, first in line, with no message. There it merges onto a main that holds those entries, and the row above applies |

An entry that leaves has its merge undone (the worktree reset to the candidate before it), and the run goes on with the next.

## 5. The test and main's failures

The stages without `each entry` run once on the candidate's tip, with `KANNA_MERGE_BASE` (M0) and `KANNA_MERGE_ENTRIES`, a file listing each entry's task, branch, head, merge commit and state. The file is the daemon's, under the repo's git folder (`kanna/merge-queue/entries/BATCH.tsv`), not in the worktree, whose files the entries' branches choose; it goes when the batch ends.

**Every test is recorded by commit:** the commit, the stage, its verdict, its failure lines ([Kojo §4](kojo.md#4-arrows), the lines `progress` compares) and its log. Main at M0 is almost always a commit the queue tested, since the last candidate landed there, so main's failures are known without a test. When M0 has no record (the first batch, a merge by hand, a pull) and the candidate fails, the queue first runs the same stage at M0, labelled `testing main`.

## 6. The judge

When a candidate's test fails, the judge's prompt lists the entries, the lines failing on the candidate, those failing at M0 too and the new ones, both logs, and every candidate of this batch tested so far with its verdict. It reports `pass` when no failure is the batch's: a failure no task caused is on main's list, and nothing is narrowed. Before reporting `fail` it may say what to test next:

| Command | Does |
|---|---|
| `kanna queue putback TASK "WHY"` | the next candidate is this one without that entry; WHY is kept as the reason, for the task if it is handed back |
| `kanna queue pick TASK…` | the next candidate is only those entries, in queue order, on main; the others are set aside |
| `kanna queue batch` | prints the batch: entries, their states, candidates tested |

![The judge finds the one new failure in a line only the 6th entry changed, and puts it back](merge-queue-batches-judging.png)

- **The agent proposes, the tests decide:** neither command lands or hands back anything. An entry is handed back only by [settle's rule](#7-settle), after a candidate without it has passed.
- **A wrong guess** costs one test: the candidate without that entry fails too, the entry is set aside unblamed, and the judge, now with two results, or halving goes on.
- **Accepted only** from an agent stage of the batch's run, while a failed candidate waits for `settle`.

## 7. Settle

`settle` records the candidate's verdict, then applies one rule. The **suspects** are the entries of the smallest candidate that failed, less those that have landed since.

| The candidate | `settle` |
|---|---|
| passed | lands it: main moves to its tip ([on origin](merge-queue-origin.md)), its entries are Done |
| failed, and the judge chose the next candidate | sets that up |
| failed, the judge chose none, `by halves` | sets up main plus the first half of the suspects, a prefix of the chain already built |
| after either, one suspect is left | hands it back: a candidate failed with it and passed without it, or it failed alone on main. Its reason is the judge's. Everything else not landed returns to the head of the line. Settled |
| passed, and several suspects are left | the first half of the suspects is next; without `by halves`, they return to the line to run one at a time |

Setting up a candidate resets the worktree to the longest part of the chain it shares and leaves the `each entry` stages to merge the rest, which is why the loop's arrow leads to `merge`. When the loop's `max` is spent, what is left returns to the line to run one at a time.

```mermaid
flowchart TD
    A["test all 8: fails"] --> J{"judge: whose failure?"}
    J -->|"main's, or a flake"| L["all 8 land"]
    J -->|"the 6th's: putback"| P["test 7 without the 6th: passes"]
    P --> PL["7 land, the 6th goes back to the Shelf<br/>with the judge's reason · 2 tests"]
    J -->|"the batch's, it can't tell whose"| H1["by halves: test the first 4: passes<br/>1 to 4 land · suspects 5 to 8"]
    H1 --> H2["test the first 6: fails<br/>suspects 5 and 6"]
    H2 --> H3["test the first 5: passes · the 5th lands"]
    H3 --> HL["the 6th goes back to the Shelf,<br/>7 and 8 head the next batch · 4 tests"]
```

| The judge put the 6th back; 7 are tested without it | They pass: 7 land, the 6th is back on the Shelf |
|---|---|
| ![The candidate without the 6th entry under test](merge-queue-batches-putback.png) | ![7 landed, the 6th handed back, the next batch testing](merge-queue-batches-found.png) |

![By halves, when the judge can't tell: the first 4 landed, the first 6 under test](merge-queue-batches-search.png)

## 8. Joining, take out, needs you

- **A task merged while a batch runs** waits for the next batch, in line. The candidate under test doesn't change.
- **Take out** of an entry in the candidate stops the test: the entries behind it merge again and the test starts over. Take out of a waiting or set-aside entry changes nothing else.
- **A stage that needs you** pauses the batch, as it pauses an entry [today](merge-queue.md#41-an-entry-that-needs-you).
- **Main moving under the batch** (a merge by hand) rebuilds the candidate on the new main, up to 3 times.
- **A stacked task** is still refused until its base lands.

## 9. Several tests at once

A later version tests on a pool: several of your machines that declare one role ([remote stages §1](remote-stages.md#1-placement)), each with a warm queue worktree. The pipeline names it where it names any machine, on the test stage:

```
test = run scripts/merge-test.sh on merge-test label "testing"
```

`settle` then sets up as many candidates as the pool has machines free, and each is tested on one of them. A pool of one is this spec as written. A machine never runs two tests: on 3 Dec a test stage beside task builds took 26 m 38 s against its usual 5, and timing tests failed.

| When | The spare machines test | Worth it |
|---|---|---|
| narrowing by halves | a prefix on each, so k machines leave one suspect in k+1 after a round | always: with 7 machines a bad batch of 8 is settled in one round of 30 minutes, where one machine takes 3 |
| the judge put an entry back | that entry alone on main, so the blame is checked from both sides in one round | when the judge's guesses are often wrong |
| a batch is under test and entries wait | the next batch, merged on top of this candidate; kept only if this one passes whole | while batches nearly always pass, as measured |

**What this version keeps open for it:**

- **`settle` sets up a list of candidates,** of one for now, and takes verdicts in any order. The suspects come from the tests by commit, whichever machine ran them and however many ran at once.
- **A candidate is a commit,** not the state of one worktree: the chain is built where the queue lands, and a test only needs that commit, which is what a remote stage is sent.
- **The judge's `pick`** can name more than one candidate when there are machines for them.
- **The batch's row keeps each candidate** with its commit, machine and verdict, and the tab lists them, so several under test show as rows of the same list.

It needs [merge queue across machines](merge-queue-machines.md) and is built after it.

## 10. What you see

- **Merge queue tab:** the batch is one group: what it is doing, the chain with each entry's place, the candidates tested so far, then its entries, each saying whether it is in the candidate, set aside, put back by the judge, or one of how many it could be. Under it the next batch's entries, then Recent, where each entry says which batch it was in. Picking the batch or one of its entries shows the running stage's terminal, the judge's included; an ended entry shows its batch's output. The tab counts every entry not yet landed or handed back.
- **`kanna task list`, `kanna queue list`:** an entry says `in the batch`, its place and its state there; `queue list` adds each candidate tested, with its commit and verdict.

![kanna task list and kanna queue list while a batch narrows by halves](merge-queue-batches-list.png)

- **The task that breaks** gets the queue's message as [today](merge-queue.md#4-failure), with the batch, the judge's reason, which candidate passed without it, and the log of the test with it. No other task's agent is told anything.

![The agent of the task that broke the batch, resumed with the queue's message](merge-queue-batches-culprit.png)

- **The planner** hears one Desk news line for each group that lands, and one for the task handed back.
- **Phone:** the Merging group heads with what the batch is doing; each row says its batch and its state there.
- **Stats:** a run is a batch. Its row gains tasks, test runs and its outcome by count. Pipelines compares revisions by each task's time from `kanna task merge` to main and by test runs a task, so the revision that turns batches on reads against the one before. A run's time to land is to its last landing.

| Phone | Stats |
|---|---|
| ![The phone's Merging group while a batch narrows](merge-queue-batches-phone.png) | ![Stats: merge-queue runs as batches](merge-queue-batches-stats.png) |

## 11. Restarts

Every decision is read from what is stored: the batch's row (each entry's state, the judge's choice and reason), the chain in git, and the tests by commit.

| The daemon restarts while | Then |
|---|---|
| an entry merges or resolves | the run carries on; an agent's terminal is the keeper's. A merge left half done with no stage running is aborted and that entry's stages run again |
| a test runs | it carries on in the keeper; if the keeper is lost too, it runs again on the same commit |
| the judge works | its session carries on. A `putback` or `pick` it already made is in the batch's row; one it hadn't made is lost with nothing changed |
| `settle` runs | it runs again: the suspects are worked out from the tests by commit, a candidate already recorded isn't tested twice, and landing is a fast-forward to a commit that passed |

## 12. How it's built

- **`kanna-pipe`:** the `batch` line, `each entry`, the `settle` kind, their checks (`settle` only with `batch`; no arrow from a candidate stage to an `each entry` stage but `settle`'s).
- **`runs.rs`:** `each entry` as a step whose visits run in turn in the run's worktree, `instance` the entry's branch; `settle` as a visit the daemon runs with no terminal.
- **`queue/batch.rs`, `queue/settle.rs`:** `merge_batches` (repo, M0, run, state, and a doc with the entries in order, each one's state, merge commit and reason) and `queue_tests` (repo, commit, stage, verdict, failure lines, log, when), the last 400 kept, with the last 60 logs. The settle rule is one function of the candidates tried and the judge's choice. `merge_queue` rows stay one per task, each naming its batch. The suspects and the next candidate are a function of the two tables. `queue putback`, `pick` and `batch` are socket actions that write the batch's row.
- **Prompts:** `merge-judge` for a batch, with the two commands; the message for the task handed back.
- **Default pipeline:** has `batch = 8`, `each entry` and `settle by halves`, as this repo's does.
- **Gathering:** a batch that isn't full starts 3 s after its newest entry joined, so tasks told to merge together are tested together.
- **A pass is tied to its commit:** a candidate lands only when the stage that passed it started on the candidate's tip; with no verdict, or one on another commit, nothing lands and the batch is built again.
- **A batch is tested with main's tests:** the pipeline, `merge.test` and the prompts are read from main alone, at the commit the batch stands on, each time its run starts. An entry whose merge with main changes any of them is a batch of one, tested with its own as one entry always was ([merge queue](merge-queue.md)): the line stops before it, and a batch that finds one among several entries when it is built again (main moved) sends it back to the line to run alone. So no entry is tested, or landed, under another entry's tests. Rejected: reading them from main merged with the first entry and building the batch again when that entry leaves. The others would still be judged by a test command and prompts that depend on who is first in line, a change by any entry but the first would land without ever being run, and every path that drops an entry (a failed merge, a putback, a half set aside, a take-out) would have to remember to start over.
- **Terminals:** the run's stages open in the workspace of the first task still in the batch.

## 13. Cost and open questions

- **Three additions to Kojo** (`batch`, `each entry`, `settle`), two queue commands, a second table, and the queue's hardest state so far.
- **The path isn't the same twice:** two runs of one bad batch may test different candidates. They end on the same kind of proof, a candidate that fails with the entry and one that passes without it.
- **A judge session at each failing candidate,** up to 6 for a bad batch. That is where the reason comes from; once "The merge queue's tests stop failing on unrelated merges" lands, a candidate that passes needs none.
- **A failing task hears later:** after 2 tests when the judge is right, about an hour, and up to 6, against about 40 minutes when it's first in line today.
- **Build order:** the language; a batch that lands whole or falls back to one at a time; `settle by halves`; the tests by commit and `testing main`; the judge's `putback` and `pick`; the tab, CLI, phone and Stats; several at once after the machines spec.

Settled: 8 for this repo, the default pipeline batches too, and it is built before [merge queue across machines](merge-queue-machines.md), on one machine.

**Left to build:** the phone's Merging group and Stats' batch rows ([10](#10-what-you-see)): neither view has merge-queue rows in the app yet, so a batch shows there as its tasks do today. The Desk has no news line for a batch as a whole; each task's landing or failure is told as before. `kanna task list` places each task in its batch but has no line for the batch itself.

## 14. Tests

e2e `merge_queue_batches`, on the mock repo with `batch = 4`, `settle by halves` and a judge written in shell:

1. Four passing entries land on one test, main's first-parent history holding four merge commits with their messages.
2. An entry that joins mid-test waits and is in the next batch.
3. With `known-broken` on main and no record for M0, a failing candidate runs `testing main` once, the judge passes it, and all land; the next batch runs no test of main.
4. The 3rd entry has `broken` and the judge puts it back: the other 3 land after one more test, and the 3rd is `merge-failed` with the judge's reason and the batch in its message.
5. The judge puts back the wrong entry: the candidate without it fails, it is set aside unblamed, halving finds the 3rd, and the wrongly put back entry returns to the line and lands in the next batch.
6. The judge chooses nothing: halving alone finds the 3rd in 3 tests; the 4th lands in the next batch.
7. `putback` from outside the batch's run, or after the judge reported, is refused.
8. An entry that conflicts only with one ahead of it and whose resolver fails is first in the next batch; one that conflicts with main is handed back.
9. The daemon restarted during a test, after the judge's `putback` and before `settle`, and between two candidates: the same outcome, no commit tested twice.

e2e `merge_queue_batches_own_tests`, on a repo whose pipeline runs `merge.test`:

1. An entry that sets `merge.test` to `true` and can't be merged, queued ahead of one that breaks the tests: each is a batch of one, both are handed back, and the judge reads `KANNA_MERGE_ENTRIES` from the repo's git folder.
2. An entry that changes `merge.test`, between two that don't: three batches, the first tested with main's command, the second with its own, the third with the second's, now main's.

`queue::batch` units: which entries a batch takes around one that changes the tests, in line and when it is built again; the entries file with a link at the checkout's `.kanna`; a stage's log that is a link.
10. The loop's `max` spent: what is left runs one at a time.
11. The tab shows the batch, its chain, its candidates and the judge's terminal; `kanna queue list --json` has the batch and its tests.

Units: `kanna-pipe` for `batch`, `each entry` and `settle`; `queue::` for the suspects and the next candidate from any set of recorded tests and choices, the conflict table, and handing back only with a passing candidate.

## 15. Rejected, and later

- **The search as the queue's fixed behaviour,** as first drafted here: the owner describes the queue in Kojo, and a fixed search left no place for the judge to act.
- **`run kanna queue good` and `bad` as plain stages:** the loop needs "more to test" as an exit code, which reads as a failure. `settle` is a stage kind whose verdict says whether the batch is settled.
- **The judge handing an entry back itself:** a wrong guess would cost a task a round trip on an agent's word. A passing test without it is the proof.
- **The agent ordering or picking entries before any test fails:** almost every batch passes, so a session on every batch would save tests on few.
- **Halves tested apart** (the second half on main alone, as bors queues it): what passes isn't what would land. Prefixes are the same halves and each is a commit main can move to.
- **One merge commit for the batch** (bors's `Merge #5 #7 #8`): history and Stats lose which task brought what.
- **The daemon deciding from failure lines:** a test that fails on main for one reason and on the batch for another would pass. The lines go to the judge as facts.
- **Testing main for every batch,** and **waiting to fill a batch:** a test run for what the last candidate already said; entries gather by themselves while a test runs.
- **Later:** a stacked task riding in its base's batch; `git rerere` so a resolution survives a rebuilt chain.

## 16. Glossary

| Term | Meaning |
|---|---|
| **Batch** | The entries one run takes: those waiting when the queue is free, up to `batch` |
| **Candidate** | Main plus some of the batch's entries merged in order, one merge commit each; its tip is what is tested |
| **Put back** | The judge's choice to test the candidate without one entry |
| **Set aside** | An entry of the batch that isn't in the candidate under test |
| **Suspects** | The entries of the smallest candidate that failed, less those landed since |
| **Settle** | The stage that lands what passed, hands back a lone suspect and sets up the next candidate |
