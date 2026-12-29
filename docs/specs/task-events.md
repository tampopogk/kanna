# Task Events

**Status:** built · **Tested:** `cargo test -p kanna-daemon` (task_events, tasks), e2e `task_events`, `task_start_fetches_main` · **Builds on:** [tasks](tasks.md), [agent messaging](agent-messaging.md), [stacked tasks](stacked-tasks.md) · **Replaces:** the planner's `merge-nudge` schedule

**A task hears when something it depends on changes.** The daemon sees the event, decides which tasks it matters to, and leaves each of those a message from `kanna`, which [agent messaging](agent-messaging.md) delivers at the end of their turn. A task has a set of events it hears, kept in the database. It can add to the set or take from it.

Without this, an ordinary task only learned main had moved when a schedule woke the planner, which ran `git merge-tree` for every task by hand. Now the daemon does it the moment main moves.

## Contents

1. [Events](#1-events)
2. [Main moving](#2-main-moving)
3. [One waiting](#3-one-waiting)
4. [Subscriptions](#4-subscriptions)
5. [Commands](#5-commands)
6. [How it's built](#6-how-its-built)
7. [Decisions](#7-decisions)
8. [Glossary](#8-glossary)

## 1. Events

| Event | Heard by default | Who gets it | Says |
|---|---|---|---|
| `main-conflicts` | yes | every started, unmerged task with a branch, not stacked, whose branch conflicts with main | `main conflicts with your branch in FILES: merge or rebase main, rerun your tests, then carry on with what you were doing.` |
| `main-moved` | no | every started, unmerged task with a branch that subscribed, stacked ones too | how many commits main has that its branch hasn't, and the latest 20 |
| `base-merged` | yes | a stacked task whose base landed in main | nothing it builds on is outside main now, so it can merge once it's done; or what it still merges after. When the queue resolved the base's conflicts with main, it also says to merge main, not the base's branch, to build on the resolution ([default merge-queue pipeline §5](merge-queue-pipeline.md#5-what-a-resolution-lands)) |
| `base-moved` | yes | a stacked task whose base's head isn't in its branch any more, or whose base is claimed again at a new commit | merge it (`git merge COMMIT`), rerun the tests, then `kanna task ready` |

**Main** is the branch the repo's main checkout is on, as for [stacked tasks](stacked-tasks.md). Messages use its real name.

`base-merged` and `base-moved` are what the stacked-task ripple always sent, now under a name. Not hearing one stops the message only: the task still goes stale, and `kanna task ready` still refuses it until it has merged.

## 2. Main moving

```mermaid
sequenceDiagram
    participant G as git
    participant L as daemon loop
    participant O as off the loop
    participant T as task's agent
    G->>L: a ref changed (the heads watcher)
    L->>O: repos, last main, each task's folder and what it hears
    O->>O: read main, stop if it hasn't moved
    O->>O: for each task merge-base, merge-tree, log
    O->>L: what it saw
    L->>L: recheck each task, apply the rules
    L->>T: message, at its turn's end
```

- **Watching:** the daemon's heads watcher ([stacked tasks](stacked-tasks.md)) follows every repo with a started task. Any ref moving makes it read main again.
- **A move** is main's branch at a new commit. The last one seen is kept per repo in the database, so a move made while Kanna wasn't running is caught when it comes back. The first look at a repo only records it. Switching the main checkout to another branch isn't a move.
- **The check** is the [conflict check](stacked-tasks.md#the-conflict-check) that ready uses: one `git merge-tree --stdin --name-only --no-messages -z` for every task whose tip or main changed, with a throwaway object folder, run in the repo. It needs no worktree and leaves the task's alone. It compares commits, so uncommitted work isn't in it. A task it didn't cover is checked on its own.
- **Skipped:** a task mid-rebase (no branch), a merged task, a task on another machine (no folder here).
- **A task's own merge** isn't told to it: merged means its branch's tip is in main, whoever moved main.
- **Off the loop:** the git runs in `runtime::off_loop`, one task after another, and a move during a check runs another afterwards ([the 20ms rule](daemon-runtime.md#2-rules)).

### Main at a task's start

**A start never waits for origin.** The worktree is made at once from origin's main as last heard, and origin's main is fetched at the same time, off the loop. The agent takes what the fetch brings, by command: Kanna never moves a worktree once `tasks.setup` or an agent has started in it.

```mermaid
sequenceDiagram
    participant D as daemon
    participant O as origin
    participant T as task's agent
    D->>O: fetch main
    D->>T: starts, told main is being fetched and its worktree's commit
    T->>T: reads and plans
    O->>D: main, or no answer
    D->>T: one message: moved, not moved, or failed
    T->>T: git merge --ff-only origin/main, then edits
```

- **The opening words** say main is being fetched and which commit the worktree is at. When the fetch has already ended, they give its result, and no message follows.
- **One message from `kanna` when it ends, always:** main hasn't moved; main moved to COMMIT by N commits, with the command that takes them; or the fetch failed and why, so the agent carries on from what it has.
- **Told once.** While the fetch runs, `main-conflicts` and `main-moved` say nothing to that task, nor afterwards about the commit its message named.
- **One fetch is shared** by tasks starting together, and one under 30 seconds old is used again. It's the merge queue's own fetch ([merging to origin's main](merge-queue-origin.md)), signed in as terminals are.
- **No fetch** for a task stacked on other tasks' branches, one that starts again in its worktree, or a repo with no origin.
- **Origin away or refusing never fails a start,** and shows in the Merge queue tab only when the repo has something in the queue.
- **An agent that takes no messages** (not Claude or Codex) isn't told of a fetch still running. A Claude or Codex whose message socket never opens gets no message either: one it can't take would hold its Shelf runner, or start it again for nothing. The opening words say to run `git fetch origin` when no message has come.
- **Stopped or done meanwhile:** a done task hears nothing. One the user stopped isn't woken for it, and hears when it's started again. One that ended its turn to wait is woken. A daemon restart fetches again for the tasks still owed the message.

## 3. One waiting

**At most one `main-conflicts` and one `main-moved` message waits per task,** as with [schedules](scheduler.md#1-a-schedule-firing). A move while one waits leaves no second one.

```mermaid
stateDiagram-v2
    direction LR
    clean --> told: conflict, message left
    told --> told: same files, same merge base (nothing)
    told --> told: other files, or its branch merged main, once the last message is taken
    told --> clean: main moves and nothing conflicts
```

- **Not told twice.** A `main-conflicts` message remembers the files and the branch's merge base with main. Another move with the same files and merge base says nothing, until the branch merges main (its merge base moves) or the conflict goes away.
- **The ripple's events aren't limited.** Stacks only sends `base-merged` and `base-moved` when a task's state changes, each with its own instruction (wait, then merge), so none can be dropped.
- **Different events** wait side by side and arrive in one prompt, as any waiting messages do.

## 4. Subscriptions

- **The default set** is in the code. A task's row keeps only what it changed from that: events it added and events it dropped. A task that changed nothing hears a new default event when one ships.
- **It lasts** as long as the task, through stops, restarts and [moves to another machine](task-transfer.md).
- **It applies when the message would go:** a task that subscribes hears the next move, not one already past. A task that unsubscribes keeps any message already waiting.

## 5. Commands

| Command | Does |
|---|---|
| `kanna task subscribe EVENT [TASK]` | Hear EVENT. From a task's terminal, TASK is that task |
| `kanna task unsubscribe EVENT [TASK]` | Stop hearing EVENT |
| `kanna task events [TASK]` | What a task hears and every event message sent to it, with whether it's delivered |

The `kanna-tasks` skill says when an agent subscribes.

## 6. How it's built

- **`task_events.rs`:** the event names and defaults, a task's `Hears` and `Sent`, `look` (git, off the loop), and `step`, which decides what a task is told from what `look` saw. `step` is pure.
- **`Tasks`:** `follow` watches the repos, `listen` runs `look`, `listened` applies `step`, and `emit` is the one way an event's message leaves. It checks `Hears`, posts the message, and keeps `Sent`.
- **Storage:** `hears` and `sent` are in the task's `doc`; each message sent is a `task_events` row (`what` is `event`) with the event and the message's ID, which is what `kanna task events` lists. The last main is a `meta` row, `main:REPO`.
- **Sender:** messages come from `kanna`, as stacks' always have.

## 7. Decisions

- **Not waiting for the fetch.** Holding the start for up to 5 seconds would give every agent the newest main, but every start would pay for it, and the agent has reading to do anyway.
- **`thread-resolved` isn't an event yet.** Markup's resolve events ("Markup: the agent hears when threads are resolved or reopened") aren't on main, and they go to whichever agent owns a doc's pane, planners included, held back 2s so an undo can cancel them. When they land they can take the `base-*` route: default on, one `emit` for each, no one-waiting rule.
- **`main-moved` reaches stacked tasks, `main-conflicts` doesn't.** A stacked task can't merge main's conflicts until its base lands, so it isn't told to. `main-moved` is only ever asked for.
- **Stopped tasks run for an event,** as for any message. That's what the schedule did.

### Rejected

- **A subscriptions table.** The task's `doc` already saves, moves and ends with the task.
- **The one-waiting rule on `base-moved`.** It would lose "claimed again" behind a waiting "stale", and a stale task would never hear its base's newest commit.

## 8. Glossary

- **Event:** something a task can hear about. Unrelated to the daemon's `Event` enum and to the `task_events` table's history of a task, which records this among other things.
- **Merge base:** the newest commit both main and a branch have: where the branch last merged main, or started.
- **Stacked:** a task with bases, built on other tasks' unmerged work.
