# The queue's main

**Status:** proposed; the choices in [§8](#8-decided) are made, not built · **Part of:** [merge queue](merge-queue.md), changes its [landing](merge-queue.md#33-landing) · **Beside:** merge queue across machines (`merge-queue-machines.md`, proposed on the MacBook Pro's `merge-queue-one-machine` branch), which has the queue itself · **Agrees with:** [merge queue batches](merge-queue-batches.md), [planner move](planner-move.md) · **Model:** [queue-origin](../../references/prototypes/queue-origin/README.md)

A project has **one merge queue**, on the machine its `merge-queue.kojo` names, and that queue's main is the project's main. A task has landed when it's there. The queue keeps origin up to date by itself, fetching before each batch and pushing what lands, and every other machine's main follows the queue's. If GitHub is away, tasks still land, and the push follows when it's back.

## Contents

[1. Why](#1-why) · [2. One queue](#2-one-queue) · [3. A batch](#3-a-batch) · [4. Where a batch starts](#4-where-a-batch-starts) · [5. When origin doesn't take it](#5-when-origin-doesnt-take-it) · [6. The other machines' mains](#6-the-other-machines-mains) · [7. Who owns what](#7-who-owns-what) · [8. Decided](#8-decided) · [9. Building it](#9-building-it) · [10. Rejected](#10-rejected)

## 1. Why

Today each machine has a queue of its own, and "landed" means that machine's main checkout moved. On 27 Dec 2026 the planner moved to the Studio. The relay fix then landed on the MacBook Pro's main, two merges behind origin, where the planner couldn't push it. Its task said Done, but it reached origin only after two more tasks carried it through the Studio's queue by hand.

One queue ends the two orders. It doesn't put a landing on origin: that still needed a planner on the right machine. So the queue does both.

## 2. One queue

```mermaid
flowchart LR
    A["a task on the MacBook Pro"] -->|"its branch, over<br/>the machines' link"| Q
    B["a task on the Studio"] --> Q["the one queue and its main,<br/>on the merging machine"]
    Q -->|"fetch, then push"| O["origin's main"]
    Q -->|"main, over the link"| M["every other<br/>machine's main"]
    Q <-.->|"a stage with on"| S["another machine"]
```

In short; the rules are in merge queue across machines:

| | |
|---|---|
| **The merging machine** | named in `merge-queue.kojo`, for example `lands = on jeremys-mac-studio`. Stages may run elsewhere (`on`); merging, `settle` and landing don't |
| **A task's branch from another machine** | goes over the machines' link as a git bundle, as a task's move does. Origin isn't involved |
| **`kanna task merge` elsewhere** | works as it does today: the task leaves the Desk and joins the one queue. If its merge fails, it comes back to its own machine's Shelf, and its agent gets the reason |
| **The Merge queue tab elsewhere** | shows the same queue in the same order, naming each entry's machine. *Take out* works from any machine |
| **The merging machine is away** | nothing lands. The last known queue shows as such, never as empty, and a new merge waits to join |

## 3. A batch

```mermaid
sequenceDiagram
    participant O as origin
    participant Q as merging machine
    participant C as every main checkout
    Q->>O: fetch main
    O-->>Q: M0
    Q->>Q: merge on M0, test the tip
    Q->>O: push the tip, never forced
    alt taken, away or refused
        Q->>Q: landed: its main moves
        Q->>C: fast-forward, when each can
    else main moved
        O-->>Q: rejected
        Q->>Q: fetch, build again
    end
```

- **The push comes first** while origin answers, so a commit someone pushed during the test is found before the landing, and git refuses to overwrite it. What lands is always what was tested.
- **The queue's main is a ref of its own** on the merging machine. The checkouts follow it, that machine's included, so changes in a checkout no longer hold a landing up. An edited `.kanna/config.json` has blocked the Studio's queue before.
- **Each candidate that passes** lands and is pushed when `settle` lands it, so a batch being narrowed lands in parts, as now.
- **A restart mid-push:** the queue pushes again. Git answers `up to date` if the first one arrived.
- **A project with no origin** works the same, without the fetch and push.
- **Main** is origin's default branch, not whichever branch the main checkout is on.

## 4. Where a batch starts

The queue looks at three mains: its own, origin's, and the merging machine's checkout, where someone may have committed by hand.

| They are | M0 |
|---|---|
| all on one line, as almost always | the newest |
| apart: each has commits another lacks | a merge of them, made in the queue's worktree and tested with the batch |
| in conflict, or origin's main was rewritten (a force push) | the queue's own main. The queue asks you what to do with the rest, and stops pushing until you say |

When M0 itself has no recorded test, a failing batch tests it first, as [batches §5](merge-queue-batches.md#5-the-test-and-mains-failures) already does.

## 5. When origin doesn't take it

Origin never stops the queue, and no task is handed back for it.

| | What the queue does |
|---|---|
| **Away,** or no answer in 60 s | lands, and owes origin the push. It tries every 30 s, slowing to 5 minutes. The tab says `2 landings aren't on origin yet` |
| **Main moved** (a push by hand, a release's merge) | fetches, builds again on the new main and tests again. After 3 times it tells the planner and goes on. Today the tasks are sent back after 3 |
| **Refused:** not signed in, a protected branch, origin's own checks | lands and owes the push, as when away, but tells you: a toast and a message to the planner, with origin's words. *Try again* is on the tab |
| **Back, and it moved meanwhile** | the two mains are apart (§4). The next batch merges and tests them; with no task waiting, the queue runs one for that alone |

- **The cost of a refusal:** if origin objects to a commit itself (a secret in it, say), that commit is already on every machine's main, and nothing after it reaches origin until it's dealt with. Stopping instead would stop every project whose main can't be pushed to.
- **A release** still builds only what's on `origin/main`, so it waits for an owed push.

## 6. The other machines' mains

- **From the merging machine, over the link:** it records main's new commit for the project. A machine whose clone lacks it asks for the missing commits as a bundle, at once or when it's next awake. It needs no origin and no sign-in, so mains stay together while GitHub is away.
- **Fast-forward only,** under the rule a [planner move](planner-move.md#5-arriving) uses: the checkout is on main, clean and behind. Otherwise it's left alone, the tab says why, and the queue doesn't wait for it.
- **Commits made by hand on another machine's main** aren't in the queue. The planner is told, and they get to main as a task or a push. The queue picks up a push at the next batch.
- **"In main"** (Done, `merges after`, `ready`, Stats) reads the recorded main when the checkout is behind it, so a checkout that can't move doesn't hide a landing. New tasks start from it too, with no fetch.
- **Changing `lands`:** the old machine sends its main, with any push it owes, before the new one starts. If the old one is gone for good, the other machines' mains hold what it sent them.

## 7. Who owns what

Agreed between the three tasks, 27 Dec 2026:

| Task | Owns | Where |
|---|---|---|
| The merge pipeline's kojo says which machines a project merges on | the one queue: `lands`, joining from any machine, order, failures, take out and resume, a merging machine that's away or changes, the tab, phone and CLI | `merge-queue-machines.md` |
| Merge queue runs its stages on other machines | where a stage runs: `on`, what travels, a stage's machine going away, what each machine needs | the same spec |
| This one | §3 to §6: the queue's main, fetch and push, the other mains | here |

Subscriptions across machines is separate: it tells a planner that origin moved. Nothing here needs it.

## 8. Decided

With the user, 27 Dec 2026:

- **One merge queue per project,** on one machine.
- **Every project with an origin pushes.** A deploy that a push sets off is a consequence of merging the task. There's no setting for it.
- **GitHub being away doesn't stop merging;** the merging machine being away may. The queue's machine stands in for origin when it has to.
- **The fetch and push ship first,** in today's separate queues, before the one queue.

Which machine merges for this repo is asked in merge queue across machines.

## 9. Building it

1. The queue's main, fetch, M0 (§4), push and §5, in each machine's queue as it is.
2. "In main" and a checkout that catches up later.
3. The other mains (§6), with the one queue.

- **Until the one queue,** two machines that both land while GitHub is away do part. The first batch after it's back merges and tests the two (§4).
- **Signed in as your terminals are:** the fetch and push run in the environment a Kanna terminal starts with, as the planner move's agent lookup does, and off the daemon's main loop. The daemon's own PATH is bare, so a `gh` credential helper may not be found there, and its git calls skip hooks, which Git LFS needs for a push. Only the merging machine has to be signed in.
- **Cost:** a fetch took 0.5 s here. Done can be ahead of origin, and the queue has one more thing to show: what it owes.
- **This repo's `push` schedule** goes once this ships. A planner move is unchanged.
- **Tests:** e2e with two private daemons and a bare origin: a push by hand during a test, and the batch lands after a second one; mains apart; origin gone while two batches land, then back, with and without a push by hand meanwhile; a hook that refuses; a restart mid-push; a dirty checkout; a rewritten main; no origin; the other machine's main follows, awake and after a sleep. A unit for each row of §4 and each of git's answers in the model.
- **Before the tab's part:** a mockup of what's owed, refused, and a checkout left behind.

## 10. Rejected

- **A queue on each machine, with origin settling the race,** as first proposed here: correct while GitHub answers, but whichever loses tests again, about 33 minutes.
- **Landing only once origin has it,** as proposed second: an outage of GitHub's would stop all merging.
- **Leaving the push to the planner or a schedule:** it would still depend on where the planner is.
- **Landing without a second test when origin moved:** main would get a merge nobody tested.
- **Rebasing the queue's commits onto origin's:** it changes commits that tasks and Stats already name.
- **A `push` stage in the pipeline:** `settle` lands in the middle of a run, and only the queue can tell a lost race from a refusal.
