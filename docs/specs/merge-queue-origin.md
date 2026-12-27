# Landing on origin

**Status:** proposed, for your pick ([§8](#8-your-pick)) · **Part of:** [merge queue](merge-queue.md), changes its [landing](merge-queue.md#33-landing) · **Agrees with:** [merge queue batches](merge-queue-batches.md), [planner move](planner-move.md) · **Model:** [queue-origin](../../references/prototypes/queue-origin/README.md)

A task has landed when **origin's main** holds it. The queue starts each batch from origin's main and pushes what passed, on whichever machine it runs. No planner or schedule takes part.

## Contents

[1. Why](#1-why) · [2. The options](#2-the-options) · [3. A batch](#3-a-batch) · [4. Where a batch starts](#4-where-a-batch-starts) · [5. When origin doesn't take it](#5-when-origin-doesnt-take-it) · [6. The other checkouts](#6-the-other-checkouts) · [7. The open tasks](#7-the-open-tasks) · [8. Your pick](#8-your-pick) · [9. Building it](#9-building-it) · [10. Rejected](#10-rejected)

## 1. Why

Today "landed" means that one machine's main checkout moved. On 27 Dec 2026 the planner moved to the Studio. Since then:

| Landed from | Now |
|---|---|
| the Studio's queue: the Codex inbox tests | on origin (`d9b5a302`), pushed by the planner |
| the MacBook Pro's queue: the relay fix | only on the MacBook Pro, on a main two merges behind origin. Its task says Done |

The planner can push only the checkout beside it, so the relay fix waits for a person, and each queue tests against a main that lacks the other's merges.

## 2. The options

| | Two queues agree | A landed fix is on origin | When a machine is away |
|---|---|---|---|
| **A. The queue fetches and pushes** | yes: origin takes one push and refuses the other | always | the others carry on |
| **B. One machine merges** (`lands`) | yes: there is one queue | only if something pushes | if it's the one that merges, nothing lands |
| **C. A, then B on top** | yes, and they never race | always | as B, until `lands` names another |
| **D. Each machine pushes on a schedule** | no | hours later, or refused | – |

**Recommended: C, building A now.** A says what landing means; B says where it happens. B without A still needs a pusher, and changing the machine would strand what the old one hadn't pushed. A without B is correct but can waste tests: when two machines merge at once, the one that loses the race tests again, about 33 minutes here. D is a stopgap and isn't a step towards the others.

## 3. A batch

```mermaid
sequenceDiagram
    participant Q as queue
    participant O as origin
    participant C as main checkout
    Q->>O: fetch main
    O-->>Q: M0
    Q->>Q: merge the entries on M0, test the tip
    Q->>O: push the tip to main, never forced
    alt taken
        O-->>Q: ok: the tasks have landed
        Q->>C: fast-forward, when it can
    else main moved
        O-->>Q: rejected
        Q->>Q: fetch, build again on the new main
    end
```

- **Origin decides:** git refuses a push that isn't a fast-forward, so of two queues exactly one lands, and what lands is always the commit that was tested.
- **Origin first, then the checkout:** changes in the main checkout no longer hold a landing up. The checkout stays behind until it can move, and the Merge queue tab says why. An edited `.kanna/config.json` there has blocked the Studio's queue before, and the same edit is there again today.
- **Each candidate that passes** is pushed when `settle` lands it, so a batch being narrowed lands in parts, as now.
- **A restart mid-push:** the queue fetches first. If origin's main holds the tip, it landed.
- **Main** is origin's default branch, not whichever branch the main checkout is on.

## 4. Where a batch starts

| This machine's main, against origin's | M0 |
|---|---|
| the same, or behind | origin's main |
| ahead: commits made by hand, or landed before this was built | this machine's main; those commits are tested and pushed with the batch |
| both have commits the other lacks | a merge of the two, made in the queue's worktree and tested with the batch. The MacBook Pro's next batch mends today's split this way |
| the two conflict | none: the queue needs you, naming the files |
| origin's main was rewritten (a force push) | none: the queue needs you, or it would push back what was removed |

When M0 itself has no recorded test, a failing batch tests it first, as [batches §5](merge-queue-batches.md#5-the-test-and-mains-failures) already does.

## 5. When origin doesn't take it

No task is handed back for any of these: its branch isn't at fault.

| | What the queue does |
|---|---|
| **Can't be reached** at the start | builds and tests on the last main it fetched |
| **Can't be reached** at landing | the batch waits as `landing`: `origin can't be reached`. It tries again every 30 s, slowing to 5 minutes. Nothing lands here alone, and the entries behind it wait |
| **Main moved** | fetches, builds again on the new main and tests again. After 3 times the planner is told that another machine keeps landing first; the queue goes on. Today the tasks are sent back after 3 |
| **Refused:** not signed in, a protected branch, origin's own checks | the queue needs you: a toast and a message to the planner with origin's words. *Try again* on the tab, or `kanna task merge --cancel` for an entry origin objects to |
| **No answer in 60 s** | as unreachable; the fetch before the next try says whether it landed |

## 6. The other checkouts

A landing doesn't depend on this section, since every batch fetches. It's what keeps new tasks from starting on an old main.

- **Told, not polled:** the machine that pushed writes origin's new main to the project's record on the replicated Shelf. A machine that was asleep reads it when it's back.
- **Each daemon follows:** it fetches, then fast-forwards its main checkout under the rule a [planner move](planner-move.md#5-arriving) uses: on main, clean and behind. Otherwise it leaves the checkout alone and shows why.
- **A batch under test** on an old main starts again as soon as its machine hears, rather than finishing a test that can't land.
- **"In main"** (Done, `merges after`, `ready`, Stats) reads origin's main when this machine's is behind it, so a checkout that can't move doesn't hide a landing.

## 7. The open tasks

| Task | Keeps | Takes from here |
|---|---|---|
| The merge pipeline's kojo says which machines a project merges on | `lands`, one queue shown on every machine, entries joining from any machine | its two open questions: who pushes (the queue, where it lands) and how other mains follow (§6) |
| Merge queue runs its stages on other machines | a stage's `on`, sending the candidate there | nothing changes: the fetch and push stay where the queue lands |
| Subscriptions across machines | publishing origin's main, planners subscribing to it | §6 uses its published value. The daemon pulls, so its planner needn't |

This repo's `push` schedule goes once this ships. A planner move is unchanged: it still carries main's commits as a bundle.

## 8. Your pick

1. **The architecture:** C, building A now (recommended), A alone, or B first.
2. **Which projects push:** pushing main can set off a deploy, so an update to Kanna shouldn't start doing it unasked.
   - **Recommended:** a line in the project's `merge-queue.kojo`, `push = origin`, which this repo gets. Being in the repo, it means the same on every machine. Without it a project lands locally, as now, and the tab says so when the project has clones on several machines.
   - **Or** every project whose main has an origin, with a line to turn it off. Nobody has to know about the line, but some project's first landing after the update is a push its owner didn't expect.
3. **Offline:** landings wait for origin (recommended), or land locally and are pushed later. The second is today's split again, only shorter.

## 9. Building it

1. The queue's fetch, M0 (§4), push and §5, with `push = origin` in Kojo. This alone ends the split.
2. "In main" and the checkout that catches up later.
3. The other machines (§6), on the Subscriptions task's published value.

- **Signed in as your terminals are:** the fetch and push run in the environment a Kanna terminal starts with, as the planner move's agent lookup does, and off the daemon's main loop. The daemon's own PATH is bare, so a `gh` credential helper may not be found there, and its git calls skip hooks, which Git LFS needs for a push.
- **Cost:** a fetch took 0.5 s here. Landing now needs the network, and the queue gains two states, waiting for origin and refused by it.
- **Tests:** e2e with two private daemons and a bare origin: both land at once and the loser lands after a second test; today's split mended; origin gone, then back; a hook that refuses; a restart mid-push; a dirty checkout; a rewritten main. A unit for each row of §4 and each of git's answers in the model.
- **After the pick:** a mockup of the tab's waiting, refused and checkout-behind states.

## 10. Rejected

- **Landing without a second test when origin moved:** main would get a merge nobody tested.
- **Rebasing this machine's commits onto origin's:** it changes commits that tasks and Stats already name.
- **Machines sending main to each other, without origin:** nothing would settle a race between two that can't see each other. Origin already does.
- **A `push` stage in the pipeline:** `settle` lands in the middle of a run, and only the queue can tell a lost race from a refusal.
