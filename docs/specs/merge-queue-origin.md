# Merging to origin's main

**Status:** step 1 of [§9](#9-building-it) is built; step 2 is proposed · **Part of:** [merge queue](merge-queue.md), changes its [landing](merge-queue.md#33-landing) · **Beside:** merge queue across machines (`merge-queue-machines.md`, proposed on the MacBook Pro's `merge-queue-one-machine` branch), which has the queue itself · **Agrees with:** [merge queue batches](merge-queue-batches.md), [planner move](planner-move.md) · **Model:** [queue-origin](../../references/prototypes/queue-origin/README.md) · **Mockup:** [the tab](../../references/mockups/merge-queue-origin.html)

A project has **one merge queue**, on the machine its `merge-queue.kojo` names, and it merges to **origin's main**. Each batch starts from origin's main, and a task has landed when origin's main has it. A machine's local main is only a checkout: the queue never builds on it, and it follows origin's. While GitHub is away, the queue's machine stands in for origin, and pushes when it's back.

## Contents

[1. Why](#1-why) · [2. One queue](#2-one-queue) · [3. A batch](#3-a-batch) · [4. While GitHub is away](#4-while-github-is-away) · [5. When origin says no](#5-when-origin-says-no) · [6. Local mains](#6-local-mains) · [7. Who owns what](#7-who-owns-what) · [8. Decided](#8-decided) · [9. Building it](#9-building-it) · [10. Rejected](#10-rejected)

## 1. Why

Today each machine has a queue of its own, and "landed" means that machine's main checkout moved. On 27 Dec 2026 the planner moved to the Studio. The relay fix then landed on the MacBook Pro's main, two merges behind origin, where the planner couldn't push it. Its task said Done, but it reached origin only after two more tasks carried it through the Studio's queue by hand.

One queue ends the two orders, but doesn't by itself put a landing on origin. So the queue merges to origin's main, not to a local one.

## 2. One queue

```mermaid
flowchart LR
    A["a task on the MacBook Pro"] -->|"its branch, over<br/>the machines' link"| Q
    B["a task on the Studio"] --> Q["the one queue,<br/>on the merging machine"]
    Q -->|"fetch, then push"| O["origin's main"]
    Q -->|"origin's main,<br/>over the link"| M["every machine's<br/>checkout"]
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
    participant C as every checkout
    Q->>O: fetch main
    O-->>Q: M0
    Q->>Q: merge on M0, test the tip
    Q->>O: push the tip, never forced
    alt taken
        O-->>Q: ok: the tasks have landed
        Q->>C: follow, when each can
    else main moved
        O-->>Q: rejected
        Q->>Q: fetch, build again
    end
```

- **M0 is origin's main,** as just fetched. Commits that are only on a local main aren't in it.
- **What lands is what was tested:** git refuses a push that isn't a fast-forward, so a commit someone else pushed during the test is never overwritten.
- **Checkouts don't matter to a landing:** changes in one, the merging machine's included, no longer hold it up. An edited `.kanna/config.json` has blocked the Studio's queue before.
- **Each candidate that passes** is pushed when `settle` lands it, so a batch being narrowed lands in parts, as now.
- **A restart mid-push:** the queue pushes again. Git answers `up to date` if the first one arrived.
- **Main** is origin's default branch, whatever branch a checkout is on.
- **A project with no origin,** or whose origin has no main yet (its GitHub repo isn't made), lands on the merging machine's main, as today.

## 4. While GitHub is away

The queue keeps going on what it last fetched, and holds what lands in a ref of its own, **the stand-in**: origin's main as last seen, plus the landings origin hasn't got.

| | |
|---|---|
| **A batch passes** | its tasks have landed, in the stand-in. The next batch starts from there, and the other machines follow it. The tab says `2 landings aren't on origin yet` |
| **GitHub is back** | the queue pushes the stand-in, and origin's main is the only one again. It tries every 30 s, slowing to 5 minutes |
| **GitHub is back, and its main moved meanwhile** | an entry named `Origin's main` goes first in line and merges the two: with the next batch, or alone when no task waits. Batches that pass before it land in the stand-in |
| **The two conflict,** or fail their tests together | the queue needs you, naming the files or the failure, and goes on landing in the stand-in |

Away means the fetch or push got no answer: no network, GitHub down, or nothing within 60 s.

## 5. When origin says no

| | What the queue does |
|---|---|
| **Main moved** (a push by hand, a release's merge) | fetches, builds again on the new main and tests again. After 3 times it tells the planner and goes on. Today the tasks are sent back after 3 |
| **Refused:** not signed in, a protected branch, origin's own checks | nothing lands: the batch waits as `landing` and the queue needs you, with a toast and a message to the planner in origin's words. It tries again every 5 minutes, or at `kanna queue retry`; `kanna task merge --cancel` takes out an entry origin objects to |
| **Main was rewritten** (a force push) while the stand-in holds landings | the queue needs you, or it would push back what was removed. With nothing owed, it starts from the new main |

No task is handed back for any of these: its branch isn't known to be at fault.

## 6. Local mains

- **Kanna reads origin's main, not the checkout's:** Done, `merges after`, `ready`, conflicts and Stats, and new tasks start from it. It's the one this machine last heard of. A task's start fetches it beside making the worktree and never waits: its agent is told when the fetch ends, and takes what came itself ([task events](task-events.md#main-at-a-tasks-start)). A task that lands on another machine is fetched for too, so its merged worktree goes ([merge queue across machines](merge-queue-machines.md#8-what-merging-to-origins-main-already-does)).
- **Heard over the machines' link:** the merging machine records main's new commit for the project. A machine that lacks it asks for the missing commits as a bundle, at once or when it's next awake. It needs no sign-in to GitHub, and it works while GitHub is away.
- **The checkout follows as a convenience,** for whoever reads files there, the planner included. It fast-forwards under the rule a [planner move](planner-move.md#5-arriving) uses: on main, clean and behind. Otherwise it's left alone and nothing waits for it.
- **Commits made on a local main** aren't merged, and new tasks don't have them. The planner is told that main there has commits origin lacks; they get in as a task or a push.
- **Changing `lands`:** the new machine starts from origin's main. If landings are owed, the old machine sends its stand-in first. If the old one is gone for good, the other machines have what it sent them.

## 7. Who owns what

Agreed between the three tasks, 27 Dec 2026:

| Task | Owns | Where |
|---|---|---|
| The merge pipeline's kojo says which machines a project merges on | the one queue: `lands`, joining from any machine, order, failures, take out and resume, a merging machine that's away or changes, the tab, phone and CLI | `merge-queue-machines.md` |
| Merge queue runs its stages on other machines | where a stage runs: `on`, what travels, a stage's machine going away, what each machine needs | the same spec |
| This one | §3 to §6: merging to origin's main, the stand-in, local mains | here |

Subscriptions across machines is separate: it tells a planner that origin moved. Nothing here needs it.

## 8. Decided

With the user, 27 Dec 2026:

- **One merge queue per project,** on one machine.
- **It merges to origin's main.** A local main isn't meaningful.
- **Every project with an origin pushes.** A deploy that a push sets off is a consequence of merging the task.
- **GitHub being away doesn't stop merging;** the merging machine being away may. The queue stands in for origin when it has to.
- **The fetch and push ship first,** in today's separate queues, before the one queue.

Which machine merges for this repo is asked in merge queue across machines.

## 9. Building it

1. §3 to §5 in each machine's queue as it is, and Kanna reading origin's main (§6): a landing no longer moves the checkout itself, so the two go together.
2. Origin's main over the machines' link (§6). What's left for it is GitHub being away, and a machine that isn't signed in to it: otherwise a machine now fetches when a task starts, when a task of its own lands on another machine, and when its own queue runs.

- **Until the one queue,** two machines that both land while GitHub is away do part. The one that pushes second merges and tests the two (§4).
- **Signed in as your terminals are:** the fetch and push run in the environment a Kanna terminal starts with, as the planner move's agent lookup does, and off the daemon's main loop. The daemon's own PATH is bare, so a `gh` credential helper may not be found there, and its git calls skip hooks, which Git LFS needs for a push. Only the merging machine has to be signed in.
- **Cost:** a fetch took 0.5 s here. While GitHub is away, Done is ahead of origin. Commits a planner makes on a local main no longer reach tasks until they're pushed.
- **This repo's `push` schedule** goes once this ships. A planner move is unchanged.
- **Tests:** e2e with two private daemons and a bare origin: both land, and the one that loses the race lands after a second test; a commit only on the local main isn't merged; origin gone while two batches land, then back, with and without a push by hand meanwhile; a hook that refuses; a restart mid-push; a dirty checkout; a rewritten main; no origin; the other machine follows, awake and after a sleep. A unit for each row of §4 and §5, and each of git's answers in the model.
- **Tested so far:** `merge_queue_lands_on_origin`, `merge_queue_origin_away` and `merge_queue_mains_apart`, with a second clone in place of the second daemon; a rewritten main, no origin and a dirty checkout are units. Two daemons come with step 2.
- **The join's terminals** are in a place of the queue's own (`where: queue`), in no window: `Origin's main` is no task's, and every task that landed has closed its workspace.
- **The tab** follows the mockup. The daemon writes its line about origin (`told` in the `queue` `list` reply) and marks the landed entries origin lacks (`offOrigin`), so every machine's tab says the same. *Try now* and *Try again* are `kanna queue retry`. A refused entry can also be taken out; `Origin's main` can't. `kanna queue list` says the same in words.

## 10. Rejected

- **A queue on each machine, with origin settling the race,** as first proposed here: correct while GitHub answers, but whichever loses tests again, about 33 minutes.
- **Waiting for GitHub to land anything:** an outage would stop all merging.
- **The merging machine's main as the project's,** with origin a copy, as proposed before this: a local main would decide what's merged, and a commit origin refuses would already be on every machine.
- **Leaving the push to the planner or a schedule:** it would still depend on where the planner is.
- **Landing without a second test when origin moved:** main would get a merge nobody tested.
- **Rebasing the stand-in onto origin's main:** it changes commits that tasks and Stats already name.
- **A `push` stage in the pipeline:** `settle` lands in the middle of a run, and only the queue can tell a lost race from a refusal.
