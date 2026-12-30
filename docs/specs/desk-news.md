# Desk news for the planner

**Status:** built · **Tested:** e2e `desk_news` (a bypassing mock Claude planner takes it unheld; a task made by a task's agent is told, the planner's own aren't), `cargo test -p kanna --test machines_news` (two machines, a planner on each, apart and back, a restart, a moved planner), `cargo test -p kanna-daemon desk_news` · **Builds on:** [one Desk](one-desk.md), [agent messaging](agent-messaging.md), [the CLI acts on its caller](cli-caller.md), [tasks](tasks.md), [the Desk view](desk-view.md)

The planning agent only learns what's on the Desk when it runs `kanna task list`. Meanwhile the user picks and shelves tasks in the Desk view, and tasks' agents merge and run `kanna task done`, so the planner reports a Desk that's no longer there. Kanna tells the project's planner about each change that moves a task on or off the Desk or Shelf, and each task made, on any of your machines, that **it didn't make itself**, as an [agent message](agent-messaging.md) from `desk`, one short line per change naming its task by ID and name, and its machine when that's another one, batched:

```text
[message from desk] task-4ec3 "Markup in the pane you're looking at" merged into main and left the Desk
task-1dfb "Fix login redirect" (on jeremys-mac-studio) moved to the Desk
task-7c6d "Window titles start with the project's name" was made on the Shelf by task-b914 "A task picked onto the Desk never arrives with its agent ended"
```

## Contents

1. [What's told](#1-whats-told)
2. [Who made the change](#2-who-made-the-change)
3. [Batching and delivery](#3-batching-and-delivery)
4. [How it's built](#4-how-its-built)
5. [Glossary](#5-glossary)

## 1. What's told

| Change | Line |
|---|---|
| A task made | `TASK was made on the Shelf by MAKER` |
| A task made to wait for others (`--after`) | `TASK was made on the Shelf by MAKER, waiting for A, B and C` |
| A Shelf task moved to the Desk | `TASK moved to the Desk` |
| A Desk task moved to the Shelf | `TASK moved to the Shelf` |
| A Desk task ended, its branch merged into main | `TASK merged into main and left the Desk` |
| A Desk task ended, not merged | `TASK ended and left the Desk, not merged into main` |
| A Shelf task ended (taken off), merged / not | `TASK merged into main and left the Shelf` · `TASK was taken off the Shelf` |
| A task queued to merge | `TASK went into the merge queue` |
| A queued task landed | `TASK merged into main and left the merge queue` (`TASK landed and left the merge queue` when the branch isn't known) |
| A queued task's merge failed | `TASK didn't merge (WHY): it's back on the Shelf, and its agent has the reason` |

- **Only tasks made and changes that move a task.** A Desk task made the active one (the user switches between Desk tasks all the time, and it changes nothing the planner works with), a task started, stopped or renamed (Shelf runners start and stop tasks all the time), a Shelf runner's turns, a task's own messages: none of these is news; the planner hears of them as before (`kanna task list`, a task's message).
- **A task made by any agent but the planner is news.** `MAKER` is the task whose terminal ran `kanna task new` (its agent's pane, or any terminal in its worktree), by ID and name, or `you` when no task made it. What it waits for is named the same way, joined with commas and a last `and`. A task made by the project's planner on another machine says `the planner of REPO on MACHINE`.
- **Merged** means the task's branch has commits of its own (its tip isn't the commit it started from, `kanna-base`) and they're all in the repo's checked-out branch (`main`, named as it is). It's decided when the task ends, before its worktree and branch are cleaned up ([task scripts](task-scripts.md)).
- **`TASK` is its ID and name,** `task-4ec3 "Docs pass"`, as messages from tasks name their sender, or the short ID alone for a task with no name. A task on another machine says so: `task-1dfb "Fix login redirect" (on jeremys-mac-studio)`. The planner runs commands on the task by its ID and tells the user its name.
- **From `desk`, not the task:** the line reports what the user or Kanna did, so the sender stays `desk` even when a task's agent ran `kanna task done`.

## 2. Who made the change

A change isn't told back to the planner that made it. Every other planner of the project hears it, so with a planner on each of two machines, one's pick is news to the other.

```mermaid
flowchart TD
    C["a change in a task's record,<br/>with who made it and on which machine"] --> P{"made on this machine, in a planning<br/>terminal of this repo?"}
    P -->|yes| X["not told: this planner made it"]
    P -->|no| N["news for this machine's planner"]
```

| Who | `who` in the record | Told? |
|---|---|---|
| This planner's `kanna task new/pick/shelve/done` | its terminal (`term-3`), on this machine | no |
| The project's planner on another machine | its terminal, on that machine | yes |
| A task's agent running `kanna task new` or `kanna task done` | the task's terminal | yes |
| The Desk view, a toast, the Task menu, ⌘1, a strip click, on any Mac | `user` | yes |
| The phone | `phone` | yes |
| The merge queue | `queue` | yes |
| `kanna task …` in a terminal outside Kanna | `user` | yes |

- **A command another machine carries out keeps its caller:** a forwarded one goes as `term-3@mbp`, and the record then says `term-3` on mbp.
- **Ending a Desk task keeps its caller:** `kanna task done` ends the agent and closes its pane, and the pane's closing is what records the task done. The daemon remembers who asked, per pane, so the `done` event says `by: term-7` instead of `daemon`; a pane closed with nobody asking is `daemon`.

## 3. Batching and delivery

```mermaid
sequenceDiagram
    participant A as the app / a task's agent
    participant D as each machine's daemon
    participant P as its planner
    A->>D: Desk view: Move to Shelf "Docs pass"
    A->>D: task's agent: kanna task done (merged)
    Note over D: news gathers until 2s pass with none new<br/>and every ended task's merge is known
    D->>D: one message from desk, two lines
    Note over P: working: the message waits
    P-->>D: idle (its turn is over)
    D->>P: [message from desk] Docs pass moved to the Shelf<br/>Ink markup merged into main and left the Desk
```

- **Each machine tells its own planner,** from the records it has, so news of a change elsewhere comes once the change has synced.
- **One message per burst:** news for a repo gathers until 2s pass with nothing new (at most 10s after the first), or up to 30s while an ended task's merge isn't known. Then the lines go out as one message from `desk`, oldest first.
- **The outcome, not each step:** a pick and a shelve in one burst say nothing. After machines were apart, the planner hears how each task ended up, in one message.
- **In the envelope, as the planner's own:** desk news reports what you or Kanna did, so it goes out in agent messaging's envelope with `from-mode` the planner's own class, as a message from you or one of your schedules does ([agent messaging §2](agent-messaging.md#2-delivery)). Claude delivers it without asking; without the envelope a Claude that bypasses prompts holds it for your approval, and several stack up asking.
- **Delivered as any message:** it never interrupts the planner's work or a question to the user ([agent messaging §2](agent-messaging.md#2-delivery)). Several still waiting go in one prompt.
- **Once, across restarts:** what a planner was told is saved, so a daemon's restart neither repeats a line nor loses one.
- **No planner, no news:** with no planning terminal running for a repo, nothing is kept: a planner that starts lists the Desk anyway, and hears what changes after that. A planner that [moves to another machine](planner-move.md#7-messages-schedules-news-and-the-phone) takes what it was told along and hears the rest there.
- **A machine paired later brings no old news:** what it had before it was paired isn't told; what it does next is.
- **`kanna task messages`** shows them, from `desk` to `planner`.
- **What the planner does with it:** the `kanna-planning` skill. It trusts the message as the Desk's state now, without listing again, and tells the user only what matters to them.

## 4. How it's built

- **The records are the source.** Beside `desk` ([one Desk §8](one-desk.md#8-how-its-built)), a task's owner writes who made it (`made`), its last change that isn't a pick or a shelve (`change`: queued, unqueued, done or a failed merge, with who and why), and whether its branch is merged (`merged`).
- **`desk_news.rs`** (daemon) is pure and unit-tested. `Told` is what one planner knows: the stamps it has seen per machine, and where each task was. `Told::news` compares a record with it and gives the changes; `Item::line` words one; `Burst` decides when they're due.
- **`tasks/telling.rs`** reads this machine's records for each repo with a planner, when the records change and at least every sync, and posts a due burst from `desk` to `planner`, in one transaction with what the planner now knows.
- **Saved** in `kanna.db`'s `meta`: `news:REPO` for each planner's `Told`, and `news.met` for what each machine had when it was first met. A planner's move carries its `Told` as `news`.
- **Merged:** `finish`'s thread decides it (`task_scripts::merge`, on `task_scripts::merged`: `kanna-base`, `merge-base --is-ancestor`), before teardown and clean-up, and the owner writes it to the record. An ended task's line waits for it.
- **Activation is history, not news:** the app (`AppDesk.activateTask`) sends `tasks {action: "activated", task: PANE, by?}` when it changes a Desk window's `active`, and the daemon records an `activated` event on the task, but tells no planner.

## 5. Glossary

| Term | Meaning |
|---|---|
| **News** | A Desk change or a task made that the planner didn't make, waiting to be told |
| **Burst** | A repo's news gathered into one message |
| **Caller** | The Kanna terminal a request came from, or `user` with none |
| **Merged** | The task's branch has commits of its own, all in the repo's checked-out branch |
