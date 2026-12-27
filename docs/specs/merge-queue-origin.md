# Landing on origin

**Status:** proposed; one queue per project is decided, [three choices](#8-your-pick) are yours · **Part of:** [merge queue](merge-queue.md), changes its [landing](merge-queue.md#33-landing) · **Beside:** merge queue across machines (`merge-queue-machines.md`, proposed on the MacBook Pro's `merge-queue-one-machine` branch), which has the queue itself · **Agrees with:** [merge queue batches](merge-queue-batches.md), [planner move](planner-move.md) · **Model:** [queue-origin](../../references/prototypes/queue-origin/README.md)

A project has **one merge queue**, on the machine its `merge-queue.kojo` names. That machine starts each batch from origin's main and pushes what passed: a task has landed when **origin's main** holds it. Every other machine's main follows. No planner or schedule takes part.

## Contents

[1. Why](#1-why) · [2. One queue](#2-one-queue) · [3. A batch](#3-a-batch) · [4. Where a batch starts](#4-where-a-batch-starts) · [5. When origin doesn't take it](#5-when-origin-doesnt-take-it) · [6. The other machines' mains](#6-the-other-machines-mains) · [7. Who owns what](#7-who-owns-what) · [8. Your pick](#8-your-pick) · [9. Building it](#9-building-it) · [10. Rejected](#10-rejected)

## 1. Why

Today each machine has a queue of its own, and "landed" means that machine's main checkout moved. On 27 Dec 2026 the planner moved to the Studio. The relay fix then landed on the MacBook Pro's main, two merges behind origin, where the planner couldn't push it. Its task said Done, but it reached origin only after two more tasks carried it through the Studio's queue by hand.

One queue ends the two orders. It doesn't put a landing on origin: that still needed a planner on the right machine. So the queue does both.

## 2. One queue

```mermaid
flowchart LR
    A["a task on the MacBook Pro"] -->|"its branch, over<br/>the machines' link"| Q
    B["a task on the Studio"] --> Q["the one queue,<br/>on the merging machine"]
    Q -->|"fetch, then push"| O["origin's main"]
    Q -->|"main, over the link"| M["every other<br/>machine's main"]
    Q <-.->|"a stage with on"| S["another machine"]
```

In short; the rules are in merge queue across machines:

| | |
|---|---|
| **The merging machine** | named in `merge-queue.kojo`, for example `lands = on jeremys-mac-studio push`. Stages may run elsewhere (`on`); merging, `settle` and landing don't |
| **A task's branch from another machine** | goes over the machines' link as a git bundle, as a task's move does. Origin isn't involved |
| **`kanna task merge` elsewhere** | works as it does today: the task leaves the Desk and joins the one queue. If its merge fails, it comes back to its own machine's Shelf, and its agent gets the reason |
| **The Merge queue tab elsewhere** | shows the same queue in the same order, naming each entry's machine. *Take out* works from any machine |
| **The merging machine is away** | the last known queue shows as such, never as empty. A new merge waits to join |

## 3. A batch

```mermaid
sequenceDiagram
    participant Q as merging machine
    participant O as origin
    participant C as every main checkout
    Q->>O: fetch main
    O-->>Q: M0
    Q->>Q: merge on M0, test the tip
    Q->>O: push the tip, never forced
    alt taken
        O-->>Q: ok: the tasks have landed
        Q->>C: fast-forward, when each can
    else main moved
        O-->>Q: rejected
        Q->>Q: fetch, build again
    end
```

- **What lands is what was tested:** git refuses a push that isn't a fast-forward, so a commit pushed by hand during a test is never skipped or overwritten.
- **Origin first, then the checkouts:** changes in a main checkout, the merging machine's included, no longer hold a landing up. An edited `.kanna/config.json` has blocked the Studio's queue before.
- **Each candidate that passes** is pushed when `settle` lands it, so a batch being narrowed lands in parts, as now.
- **A restart mid-push:** the queue fetches first. If origin's main holds the tip, it landed.
- **Main** is origin's default branch, not whichever branch the main checkout is on.
- **Changing `lands`** strands nothing: all that landed is on origin, where the new machine starts.

## 4. Where a batch starts

| The merging machine's main, against origin's | M0 |
|---|---|
| the same, or behind | origin's main |
| ahead: commits made there by hand | its own main; those commits are tested and pushed with the batch |
| both have commits the other lacks | a merge of the two, made in the queue's worktree and tested with the batch |
| the two conflict | none: the queue needs you, naming the files |
| origin's main was rewritten (a force push) | none: the queue needs you, or it would push back what was removed |

When M0 itself has no recorded test, a failing batch tests it first, as [batches §5](merge-queue-batches.md#5-the-test-and-mains-failures) already does.

## 5. When origin doesn't take it

No task is handed back for any of these: its branch isn't at fault.

| | What the queue does |
|---|---|
| **Can't be reached** at the start | builds and tests on the last main it fetched |
| **Can't be reached** at landing | the batch waits as `landing`: `origin can't be reached`. It tries again every 30 s, slowing to 5 minutes, and the entries behind it wait ([your pick](#8-your-pick)) |
| **Main moved** (a push by hand, a release's merge) | fetches, builds again on the new main and tests again. After 3 times it tells the planner and goes on. Today the tasks are sent back after 3 |
| **Refused:** not signed in, a protected branch, origin's own checks | the queue needs you: a toast and a message to the planner with origin's words. *Try again* on the tab, or `kanna task merge --cancel` for an entry origin objects to |
| **No answer in 60 s** | as unreachable; the fetch before the next try says whether it landed |

## 6. The other machines' mains

- **From the merging machine, over the link:** it records main's new commit for the project. A machine whose clone lacks it asks for the missing commits as a bundle, at once or when it's next awake. It needs no sign-in to origin, and it works for a project that doesn't push.
- **Fast-forward only,** under the rule a [planner move](planner-move.md#5-arriving) uses: the checkout is on main, clean and behind. Otherwise it's left alone, the tab says why, and the queue doesn't wait for it.
- **Commits made by hand on another machine's main** aren't in the queue. The planner is told, and they get to main as a task or a push. The queue picks up a push at the next batch.
- **"In main"** (Done, `merges after`, `ready`, Stats) reads the recorded main when the checkout is behind it, so a checkout that can't move doesn't hide a landing. New tasks start from it too, with no fetch.

## 7. Who owns what

Agreed between the three tasks, 27 Dec 2026:

| Task | Owns | Where |
|---|---|---|
| The merge pipeline's kojo says which machines a project merges on | the one queue: `lands`, joining from any machine, order, failures, take out and resume, a merging machine that's away or changes, the tab, phone and CLI | `merge-queue-machines.md` |
| Merge queue runs its stages on other machines | where a stage runs: `on`, what travels, a stage's machine going away, what each machine needs | `merge-queue-runners.md`; most of it is in `merge-queue-machines.md` §4 already, and the two become one text |
| This one | §3 to §6: fetch, push, origin away or refusing, the other mains | here |

Subscriptions across machines is separate: it tells a planner that origin moved. Nothing here needs it.

## 8. Your pick

1. **Which projects push:** pushing main can set off a deploy, so an update to Kanna shouldn't start doing it unasked.
   - **Recommended:** those whose `lands` line says `push`, which this repo's gets. Without it a project lands on the merging machine, the other mains follow, and origin waits for a person.
   - **Or** every project whose main has an origin, with a word to turn it off. Nobody has to know about the line, but some project's first landing after the update is a push its owner didn't expect.
2. **Origin can't be reached:**
   - **Recommended:** landings wait. Done always means on origin, and a commit origin would refuse never gets onto every machine's main. An outage of GitHub's stops the queue.
   - **Or** land on the merging machine and push when origin is back. With one queue this no longer splits main, so it costs less than it did, but Done can be ahead of origin.
3. **Which part first:**
   - **Recommended:** the fetch and push, in the queues as they are. Origin lets only one of two queues land at a time, so it ends the split by itself while the one queue, the larger work, is built.
   - **Or** both together: one change to get used to, and the split can happen again until then.

Which machine merges for this repo is asked in merge queue across machines.

## 9. Building it

1. Fetch, M0 (§4), push and §5.
2. "In main" and a checkout that catches up later.
3. The other mains (§6), with the one queue's records.

- **Signed in as your terminals are:** the fetch and push run in the environment a Kanna terminal starts with, as the planner move's agent lookup does, and off the daemon's main loop. The daemon's own PATH is bare, so a `gh` credential helper may not be found there, and its git calls skip hooks, which Git LFS needs for a push. Only the merging machine has to be signed in.
- **Cost:** a fetch took 0.5 s here. Landing now needs the network, and the queue gains two states, waiting for origin and refused by it.
- **This repo's `push` schedule** goes once this ships. A planner move is unchanged.
- **Tests:** e2e with two private daemons and a bare origin: a push by hand during a test, and the batch lands after a second one; both have commits; origin gone, then back; a hook that refuses; a restart mid-push; a dirty checkout; a rewritten main; the other machine's main follows, awake and after a sleep. A unit for each row of §4 and each of git's answers in the model.
- **After the pick:** a mockup of the tab's waiting, refused and checkout-behind states, in the one queue's mockup.

## 10. Rejected

- **A queue on each machine, with origin settling the race,** as first proposed here: correct, but whichever loses tests again, about 33 minutes. You chose one queue.
- **One queue that leaves pushing to the planner or a schedule:** a landing would still wait on where the planner is.
- **Landing without a second test when origin moved:** main would get a merge nobody tested.
- **Rebasing this machine's commits onto origin's:** it changes commits that tasks and Stats already name.
- **A `push` stage in the pipeline:** `settle` lands in the middle of a run, and only the queue can tell a lost race from a refusal.
