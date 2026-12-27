# Merge queue across machines

**Status:** proposed, to settle with the user before building (decided by the user 10 Dec 2026: one queue per project, described by the project's kojo) · **Part of:** [merge queue](merge-queue.md) · **Builds on:** [Kojo](kojo.md), [remote stages](remote-stages.md), [tasks across machines](machine-tasks.md), [the project record](mobile-machines.md#1-the-project-record), [machine links](machine-links.md), [task transfer](task-transfer.md), [agent messaging across machines](agent-messaging.md) · **Mockup:** [`references/mockups/merge-queue-machines.html`](../../references/mockups/merge-queue-machines.html) · **Replaces:** the stopped task "Merge queue runs its stages on other machines" (its branch `merge-queue-remote-runners`, spec `merge-queue-runners.md`, never merged)

A project has **one merge queue**. Its `.kanna/pipelines/merge-queue.kojo`, which the project's owner writes, says where it runs: the machine whose main it **lands** on, and for each stage which machine runs it. A task on any of your machines that is told to merge joins that one queue; every machine's Merge queue tab, the phone and `kanna queue list` show the same entries, each entry's and stage's machine named. Kanna picks no machine itself: it follows the kojo.

**Why:** today every machine with a project's tasks runs its own queue on its own main checkout. On 10 Dec 2026 a task on jeremys-mac-studio merged into the Studio's main while the MacBook Pro's main and its scheduled push knew nothing of it; that merge sat in `landing` because the Studio's main checkout had local changes to `.kanna/config.json`; and the MacBook Pro's Merge queue tab counted 1 (`controller.merging.count`, every Shelf task with a queue on any machine) while its page, which asks only the project root's machine, said *Nothing is merging.*

![The Merge queue tab on gus-macbook-pro: an entry from jeremys-mac-studio testing on jeremys-mac-studio, its terminal there live below; main is gus-macbook-pro's](merge-queue-machines.png)

## Contents

1. [How others place one queue](#1-how-others-place-one-queue)
2. [The kojo](#2-the-kojo)
3. [Joining from another machine](#3-joining-from-another-machine)
4. [Stages on other machines](#4-stages-on-other-machines)
5. [Failures, take out and resume](#5-failures-take-out-and-resume)
6. [One queue on every surface](#6-one-queue-on-every-surface)
7. [Offline: wait, don't fail](#7-offline-wait-dont-fail)
8. [Other machines' mains, and origin](#8-other-machines-mains-and-origin)
9. [Migration](#9-migration)
10. [Tests](#10-tests)
11. [Rejected](#11-rejected)
12. [Glossary](#12-glossary)

## 1. How others place one queue

| System | Where the queue and the landing are | How work reaches a machine | No machine to run it |
|---|---|---|---|
| GitHub merge queue | one per branch, on GitHub, which owns the branch; it builds `gh-readonly-queue/main/pr-N-SHA` and fast-forwards main to it | required checks run on runners picked by `runs-on` labels (a self-hosted runner's name is one more label) | the check stays queued; the entry fails after the branch's check timeout (60 min by default) |
| bors-ng | one per repo, on the bors server; it pushes `staging` and fast-forwards master | CI picks `staging` up, with its own runner routing | waits for the status, up to bors's timeout |
| Zuul | one scheduler; a shared gate queue per project set, speculative merges; Gerrit submits | its mergers build the merged tree and executors push it to nodes that Nodepool gives for a nodeset's labels | the node request waits; the job isn't failed for want of a node |
| Buildkite, GitLab runners | the pipeline's server | a step's `agents: {queue: …}` tags, a job's `tags:`; a runner takes a job whose tags it all has | pending (*stuck: no active runners with these tags*), until a job timeout |

What they share, and this design takes: **one landing authority that owns the branch**, the queue living with it; **work routed to machines by name or label in the pipeline file**, the landing never; **a job with no machine waits and says why**, bounded by a timeout the pipeline sets. Here the landing authority is the machine whose main checkout the kojo names, since a Kanna project's main is a checkout on one of your machines, not a server.

## 2. The kojo

This repo's file, as proposed ([Kanna's merge pipeline](kanna-merge-pipeline.md)):

```
lands   = on gus-macbook-pro push
batch   = 8
merge   = run git merge --no-ff -m "$KANNA_MERGE_MESSAGE" "$KANNA_MERGE_HEAD" each entry label "merging"
resolve = agent prompt merge-resolve verdict each entry label "resolving conflicts"
test    = run scripts/merge-test.sh on jeremys-mac-studio, here within 2h label "testing"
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

- **`lands = on PLACEMENT [push]`** (new, merge-queue pipelines only): the machine whose main checkout the queue lands on, and where the queue itself lives. PLACEMENT is a machine's name or a role that **exactly one** of your machines declares (`machine.roles`): main is one checkout, so a role two machines declare is an error (`lands on release: gus-macbook-pro and jeremys-mac-studio both declare it`), as is `any` or a list. `push` pushes main to origin after each landing ([8](#8-other-machines-mains-and-origin)).
- **A stage's `on`** is Kojo's placement ([Kojo §3](kojo.md#3-attributes)): a name, a role, `any` or `here`, and now **a list in order of preference** (`on jeremys-mac-studio, here`, `on merge-test, here`): a name and a role together is a list. The next item is tried only when no machine of the one before can take the stage ([7](#7-offline-wait-dont-fail)). A list of roles is the "both": a name pins a machine, a role takes whichever declares it.
- **`here` is the landing machine** in a merge-queue pipeline, since that is where its run lives. A stage with no `on` runs there.
- **Checked** by `kanna pipeline check merge-queue` and when an entry starts: `lands` admitted only in `merge-queue.kojo`, at most once, its placement answered by exactly one machine; each stage's placements answered by some machine (`no such machine`, [remote stages §1](remote-stages.md#1-placement)). A pipeline whose `resolve` is placed off the landing machine is a warning: a conflicting merge can't travel ([4](#4-stages-on-other-machines)). `on` is an error on an `each entry` stage or `settle` ([batches](merge-queue-batches.md#3-the-pipeline)): they build and land the candidate, in the queue's own worktree.
- **Which copy counts:** `lands` is read from main, the stages from the merge ([merge queue §3.2](merge-queue.md#32-the-pipeline-interface)). A branch that edits a stage or its `on` runs its own; a branch that edits `lands` still lands where main says, and its line applies from the next run. A [batch](merge-queue-batches.md) lands whole where main said when it started, and its stages come from main merged with its first entry.
- **When a landing changes `lands`,** the old machine sends main to the new one ([8](#8-other-machines-mains-and-origin)), then its waiting entries as joins, in their order. Until the new machine's main has moved, they wait where they are and say why.

**A pipeline that names no machine,** and the default pipeline, which has none:

| The project is cloned on | With no `lands` line, the queue lands on |
|---|---|
| one machine | that machine: everything as today |
| several | the project record's `queue` field ([6](#6-one-queue-on-every-surface)); when it's empty, the first `kanna task merge` sets it to the project's planner machine ([mobile machines §2](mobile-machines.md#2-which-machine-a-repos-planner-is-on)), the machine you plan it on, computed alike on every machine |

`kanna queue move MACHINE` changes the field for a project with no `lands` line, and tells you to write one; with a `lands` line it is refused, naming the file. The default, unlike today, never lands a task where it happens to run.

## 3. Joining from another machine

```mermaid
sequenceDiagram
    participant T as task's machine (studio)
    participant L as landing machine (mbp)
    participant O as other machines
    T->>T: kanna task merge: refusals checked here (uncommitted, merges after)
    T->>L: transfer stream: the branch to its head as a bundle, less what mbp's clone has
    L->>L: refs/kanna/queue-in/TASK at the head, the entry last in line
    L-->>T: queued, position N (the agent quits, as today)
    L-->>O: the entry's record replicates
    L->>L: its turn: queue/TASK-N at main M0, the pipeline
    L->>L: lands: git merge --ff-only in mbp's main checkout
    L-->>T: the task's record Done, and main's bundle (8)
```

- **Where it goes:** the task's daemon reads the landing machine from its own main's kojo, else the record's `queue` field ([2](#2-the-kojo)). The landing machine reads its own, and refuses an entry if they disagree (`this queue lands on jeremys-mac-studio now`); the task's machine retries there. The task's machine checks the merge's pipeline against its own main, so `kanna task merge` can refuse at once; the landing machine checks again against its main, which may be newer, and a refusal there reaches the task as a failure does ([5](#5-failures-take-out-and-resume)).
- **The branch travels by bundle** on a `transfer` stream, `args {queue, task, head, message, by}`: [transfer's](task-transfer.md#2-what-moves) `bundle` of the branch at the recorded head, less what the landing clone has. Nothing goes through origin, so the task's machine needs no push credentials and the entry doesn't depend on it after this: it can sleep. The landing machine keeps the head as `refs/kanna/queue-in/TASK` until the entry ends.
- **Order** is arrival at the landing machine, as GitHub and bors order by when the merge was asked of them. A request that waited for an offline landing machine ([7](#7-offline-wait-dont-fail)) goes behind the entries already there.
- **The task** leaves the Desk or Shelf of its own machine, as today; its record says `queued` with the entry's id. Its worktree and branch stay on its machine until Done.
- **The run's terminals** go in a queue workspace of the project on the landing machine, for every entry, instead of the task's workspace, which a task on another machine doesn't have there ([merge queue §6](merge-queue.md#6-how-its-built)).

## 4. Stages on other machines

A stage whose `on` places it elsewhere runs as a [remote stage](remote-stages.md) of the run, which is one entry's or a [batch's](merge-queue-batches.md): built, so this adds only what the queue needs. Absorbed from the stopped runners task:

- **The merged tree** goes over as the queue branch's bundle at the visit's start (the merge commit X, or a batch's candidate, with every merge in its chain), less what the other clone has; nothing is pushed.
- **A warm worktree:** a queue stage uses `.kanna-worktrees/merge-queue-LANDING` (`merge-queue-gus-macbook-pro`) in that machine's clone, reset to the bundle's commit as the queue's own worktree is, and kept, so its build stays warm from one entry to the next. A task's remote stages keep their fresh `work-ID` worktrees.
- **Its own slot,** outside `shelf.runners`: a queue stage doesn't wait behind that machine's Shelf; `queue.slots` in its settings (default 1, 0 for none) caps how many queues' stages it runs at once.
- **The warm machine first:** when a role or `any` lets several machines take a queue stage, for 15 s after the offer only the one that ran this project's last queue stage is granted, since its build is warm; then the first to ask. That is the build queue's preference for the Mac with the mirror ([build queue §2](build-queue.md#2-matching-and-cancelling)).
- **The queue's variables** (`KANNA_MERGE_HEAD`, `_MESSAGE`, `_TEST`, and a batch's `_BASE` and `_ENTRIES`) go with the worker and are set in its terminal; the file `KANNA_MERGE_ENTRIES` names is written there too.
- **The result comes back** in the worker's record (verdict, answer, feedback), and the stage's **whole output** on the transfer-back stream, kept in the entry's log under `testing · jeremys-mac-studio`, instead of the record's last 64 KB.
- **A batch's tests** are recorded by commit on the landing machine, with the machine that ran each, so `settle` narrows the same wherever they ran. `testing main` follows the test stage's `on`. A pass counts only for the commit that was sent.
- **The judge can be placed too:** its `kanna queue putback`, `pick` and `batch` go over the link to the landing machine, which holds the batch, and are accepted only from that run's stage.
- **A merge in progress can't travel:** `merge` and `resolve` stay on the landing machine (no `on`), which the check warns about otherwise.

**What a machine needs to run queue stages:** Kanna at the landing machine's protocol, linked; a clone of the project; the project's build tools; and one run of the stage's command there by hand, its failures fixed in their own task, before a kojo names it. For this repo on the Studio: Rust, Zig by the scripts, its build volume in `build.local.json`.

**Linux** (the R720, a later step, from reading the code; `scripts/merge-test.sh` has never run there): the script's steps should work, with the build in the kept worktree's own `target/` since `kanna_targets` needs `plutil`; every crate's Apple-only code is behind `cfg`, and four tests are macOS-only. A Linux run would be the first test of the keeper's Linux paths, `/proc` detection, inotify, `mdns-sd` and XDG paths, all of which ship in the Linux daemon. Likely snags: a hard-coded `/usr/bin/sqlite3`, `lsof` in a test helper, `/bin/sh` being dash.

Later, each its own task: one stage on several machines at once (`on merge-mac & merge-linux`, an instance per side, passing when all pass), once the suite has passed on Linux by hand; several candidates tested at once on a pool ([batches §9](merge-queue-batches.md#9-several-tests-at-once)); and lower priority for task terminals than queue stages, since a test beside task builds took 26 m 38 s against its usual 5 on 3 Dec.

## 5. Failures, take out and resume

- **A failure** goes back to the task's own machine: the landing machine sets the task's record `merge_failed`, so its machine puts it on its Shelf as `merge-failed`, and sends the task's agent the queue's message across machines ([agent messaging](agent-messaging.md)), as from `queue-…`. The task's daemon fetches the kept log from the landing machine (`file.read` on `kanna/merge-queue/QUEUE.log`) into its worktree's `.kanna/tmp/QUEUE/`, so the message's path is local. A resolver that couldn't resolve says what each side wanted, as today.
- **Take out** (`kanna task merge --cancel`, the tab's Take out) on any machine goes to the landing machine, which stops the run, or takes the entry out of its batch ([batches §8](merge-queue-batches.md#8-joining-take-out-needs-you)), and answers. A request still waiting to join is taken back on its own machine at once. While the landing machine is away it is recorded on the entry's record and applied when that machine is back: *Taking it out when gus-macbook-pro is back. If it lands first, it has landed.*
- **Resume** of a paused entry (Resume, `kanna run resume RUN`) goes to the landing machine, where the run is; while that machine is away it is refused, saying so, since it starts an agent there.
- **The planner told** is the landing machine's planner for the project, plus the task's machine's when that differs, both by Desk news.

## 6. One queue on every surface

![The same queue on both machines: the same rows and the same count](merge-queue-machines-both.png)

- **The entries are records** of the replicated Shelf ([tasks across machines §1](machine-tasks.md#1-the-replicated-shelf)), kind `queue-`, written by the landing machine only: project, task, name, from (the task's machine), head, state, stage, label, the stage's machine and terminal, `since`, `why`, `needs`, its batch and its place and state there, and when it ends `landed` or `failed` with the time. A batch is a record too, kind `batch-`: its entries in order, what it is doing, and each candidate's commit, machine and verdict; the logs stay on the landing machine. The project record gains `queue` (the landing machine's key) and `queueSeen` (when it last wrote).
- **One reader:** `queue::view(project)` turns those records into the rows: live ones in order, grouped by batch, then the last 8 that ended. Live is every entry not yet landed or handed back, in the batch, set aside or waiting. `queue list` answers with them and `live`, their count. The tab's title count, its rows, the phone's Merge queue and `kanna queue list` all take that one reply, so the count is the rows shown as live and cannot differ from them. `controller.merging.count` goes.
- **The live terminal** of a stage on another machine is drawn by its qualified ID (`term-4@jeremys-mac-studio`) over that machine's link, read-only, as the remote stage's watch tab draws it ([remote stages §6](remote-stages.md#6-seeing-it)).
- **Every row names machines:** `from` the task's machine, and the running stage's (`testing on jeremys-mac-studio`, `testing here`); the header names where it lands (`Merging into main a3f2 on gus-macbook-pro`). Recent rows say where each was tested.

![kanna task merge and kanna queue list on jeremys-mac-studio; a merge asked while gus-macbook-pro is offline](merge-queue-machines-cli.png)

![The phone's Merge queue: the same entries; the landing machine offline](merge-queue-machines-phone.png)

## 7. Offline: wait, don't fail

![The tab on jeremys-mac-studio while gus-macbook-pro is offline: the queue as it last said, dimmed, never empty](merge-queue-machines-away.png)

| When | Then |
|---|---|
| the landing machine is offline | every surface shows the entries as its records last said, dimmed, under *gus-macbook-pro is offline since 14:02*; the count stays, dimmed. Never *Nothing is merging* |
| a task is told to merge then | its machine records the request (durable, in `transfers`), the task shows `waiting to join` with why, and the bundle goes when the landing machine is back |
| a stage's machine is offline before the stage starts | the next item of its `on`; with none left, the entry waits as `testing waits for jeremys-mac-studio, offline since 14:02`, and the rest of its batch and the entries behind it wait |
| it goes offline mid-stage | the stage carries on there in its keeper. A `run` stage away 5 minutes is offered again (the next item may take it), its late result dropped by epoch; an agent stage waits, since a second session would repeat the first's cost |
| a stage outlasts its `within` | the stage fails as `timed out`, which the pipeline's arrows handle (the default: the judge) |

![A stage placed on jeremys-mac-studio alone, which is offline: the entry waits and says until when](merge-queue-machines-stage-offline.png)

**Why wait:** a failure goes to the task's agent, who can't bring a machine back, and you said merge, which is still what you want. Waiting is what Zuul, GitLab and Buildkite do with work no machine can take. The owner bounds it in the kojo with `within`, as GitHub bounds a check with its timeout; the owner who wants no waiting writes `, here`.

## 8. Other machines' mains, and origin

![jeremys-mac-studio's main following gus-macbook-pro's landings, and waiting on local changes](merge-queue-machines-follow.png)

- **The landing machine sends main** after each landing: a bundle of the new main, less what each clone has, on a `transfer` stream `args {main, project, from, to}`, to every machine with a clone (`clone:KEY` in the project record). Each keeps it as `refs/kanna/main` and moves its own main: `git merge --ff-only` in its main checkout, or `update-ref` when main isn't checked out.
- **A checkout that can't move** (local changes to the files main changes) waits and says why on that machine's Machines tab and in `kanna queue list`, trying again when its refs or files change and every 30 s. It never holds the queue up: this is where 10 Dec's `landing` wait goes.
- **A main that has its own commits** (landed by hand there) doesn't move; it's shown as diverged with the commits, and its planner is told. Bringing them in is a task.
- **Tasks there** hear `main-moved` and `main-conflicts` from their own main moving, as today.
- **Origin:** only the landing machine pushes main. With `lands = on MACHINE push` it pushes after each landing (`git push origin main`, fast-forward only, with that machine's credentials); a refused push is shown on the tab's header and retried at the next landing. Without `push`, pushing stays yours (this repo's planner schedule `push`, which runs on the MacBook Pro). A machine that's away catches up from the landing machine's bundles, not from origin.

## 9. Migration

When a machine with this version starts, it reads the landing machine for each project ([2](#2-the-kojo)). For each queue it holds:

- **On the landing machine:** nothing changes; its entries become records.
- **On another machine:** its entries that haven't started go to the landing machine as joins ([3](#3-joining-from-another-machine)), oldest first. A running or `landing` entry is stopped, its main left as it was, and joins the same way: its tests run again there. A running batch is stopped too: what it already landed stays, and each entry left joins on its own, in order. A paused one keeps its answers in the log and joins as queued. Its queue worktree stays until its build is evicted.
- **Commits already landed** on a non-landing main (10 Dec's on the Studio) are a diverged main ([8](#8-other-machines-mains-and-origin)): shown, and the planner is told.
- **Older daemons** don't know the records: a machine on an older version keeps its own queue, and the landing machine's tab names it under *Machines with an older Kanna run their own queue*.

## 10. Tests

e2e `merge_queue_machines`, two paired private daemons (`a` and `b`, iroh loopback, as `machine_remote_task`) on the mock repo, with `lands = on a` and `test = run sh -c "$KANNA_MERGE_TEST" on b, here`:

1. A task on `b` merges: its branch reaches `a` by bundle, its test runs on `b` (the stage row's machine `b`, in its kept `merge-queue-a` worktree, a second entry finding its build warm, `KANNA_MERGE_HEAD` set, its whole output in the entry's log), and it lands on `a`'s main; `b`'s main fast-forwards to it.
2. Both apps' tabs show the same entry, `from b`, `testing on b`, with the same count; `kanna queue list --json` on each gives the same rows, and the count equals the live rows.
3. A failing entry from `b`: `b` puts the task on its Shelf as `merge-failed`, its agent gets the message, and the log is in its worktree.
4. `a` stopped: `b`'s tab shows `a is offline` with the entries as last said and the count kept; a merge on `b` waits to join and joins when `a` is back. `b` stopped mid-test with `on b` alone: the entry waits and says so, and with `, here` the test runs on `a` after the away limit (shortened for the test).
5. Take out from `b` of an entry on `a`.
6. Migration: `b` with an entry in its own queue from before restarts on this version; the entry joins `a`'s queue and lands there.
7. A branch that changes `lands` to `b` lands on `a`; the entry queued behind it moves to `b` and lands there.
8. A batch of three, two from `b` and one from `a`, with `broken` in one of `b`'s: every candidate is tested on `b`, the other two land on `a`'s main, and `b` gets its task back. Both tabs count three until then.

Units: `cargo test -p kanna-pipe` for `lands` (parse; only in `merge-queue.kojo`; exactly one machine; not a list) and `on` lists; `-p kanna-daemon queue::` for `view` (the count is the live rows, ended rows aren't counted, a landing machine away keeps its rows marked stale) and the landing machine chosen from main's kojo (never the branch's), else the field, else the planner machine.

## 11. Rejected

- **A queue per machine, the tab merging them** (the done task "Merge queue tab shows merges on every machine"): it fixes the count but keeps two mains moving apart, which is the problem.
- **Kanna choosing the landing machine** (reachable, least busy): main would hop between checkouts. The owner writes it once.
- **Origin as the hop** (push the branch, the landing machine fetches; land by pushing main): every task's machine needs push credentials, and origin moves before the landing checkout does.
- **Falling back to another landing machine** when it's offline: two mains again. Entries wait instead.
- **The landing machine in `.kanna/config.json`:** the queue's description belongs in its kojo, with its stages; one file says where everything runs.
- **Roles only, as the runners spec had it:** names are what a project owner with two machines writes; roles stay for "whichever of these".

## 12. Glossary

| Term | Meaning |
|---|---|
| **Landing machine** | the machine the kojo's `lands` names: the queue lives there and lands on its main checkout |
| **Join** | a merge asked on another machine: its branch sent as a bundle, its entry made on the landing machine |
| **Warm worktree** | `merge-queue-LANDING` on a machine that runs the queue's stages, kept so its build stays warm |
