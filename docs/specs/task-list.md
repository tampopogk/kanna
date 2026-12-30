# Task list

**Status:** built · **Builds on:** [Desk](desk.md#5-cli), [tasks](tasks.md#7-cli), [blocked tasks](task-dependencies.md), [agent messaging](agent-messaging.md), [task scripts](task-scripts.md) · **Code:** `crates/kanna/src/commands/task.rs` (the text), `crates/kanna-daemon/src/tasks.rs` (`merged`, `replied`)

`kanna task list` is how the planning agent, and you, see what's on the project's [one Desk](one-desk.md) and what waits on its Shelf, the same on every machine. It reads the Desk first, then the tasks in the merge queue, then the Shelf, each under its own heading, with one short row per task, so the Desk's state reads at a glance. Its STATE says when a task's branch is already in main (`merged`) and when the task has said something to the planner that the planner hasn't had yet (`replied`), so a finished task never reads as one still to merge.

## Contents

1. [The output](#1-the-output)
2. [Rows](#2-rows)
3. [STATE](#3-state)
4. [Which tasks](#4-which-tasks)
5. [--json](#5---json)
6. [How it's built](#6-how-its-built)
7. [Rejected](#7-rejected)

## 1. The output

Run in the kanna repo, with Codex as one Shelf task's agent and every other task on the default:

```text
$ kanna task list
Desk · 3 of 3
task-66b7  Crash capture and restart                    merged   idle 3h
task-d1dc  Ink 1: threads with marks                    working
task-ffb6  Fix the flaky keeper take-back restart test  idle     idle <1m

Shelf
task-7804  Reload changed images in markdown            stopped
task-9387  Agent permission prompts setting             replied
task-2d07  Shelf history                                stopped  codex
task-3300  Desks are windows to ⌘` and the CLI          blocked  waits for "Next Window skips minimized windows"
task-aa69  Cloud 12: Build jobs and iOS from remote     blocked  waits for "Cloud 7: xcodebuild redirect to a build Mac"
```

The Desk's heading counts its tasks, over the limit too (`4 of 3`). Tasks in the [merge queue](merge-queue.md) come between the Desk and the Shelf, under **Merging**.

With `--all`, every repo's tasks, and a row of another repo names it; the Desk's heading has no count, since each project has its own three:

```text
$ kanna task list --all
Desk
task-ffb6  Fix the flaky keeper take-back restart test  idle     idle <1m

Shelf
task-7804  Reload changed images in markdown            stopped
task-151a  send-key                                     stopped  ~/work/kmux
```

With `--include-done` and a QUERY, a third heading lists the done tasks of the same repos that match, newest first, each ending with when it was done, so an agent can check whether work was done already before it makes a task:

```text
$ kanna task list send enter --include-done
Shelf
task-7804  kanna send presses Enter                     stopped

Done
task-3c1a  kanna send submits in codex                           done 3d ago
```

Without a QUERY it lists the 5 tasks done last, a cheap look at what just finished, and says how many more there are:

```text
$ kanna task list --include-done
…

Done
task-41bb  Rate limiting                                         done 2h ago
task-3c1a  kanna send submits in codex                           done 3d ago
task-9e02  Shelf history                                         done 3d ago
task-77d0  Agent permission prompts setting                      done 4d ago
task-0b5e  Crash capture and restart                             done 5d ago
… 214 more done: add words to search them
```

### Several machines

Once you have more than one machine, every row ends `on MACHINE`, and the list is the same whichever machine you run it on, with each task's idle time by the clock of the machine that runs it:

```text
$ kanna task list
Desk · 3 of 3
task-66b7  Crash capture and restart                    merged   idle 3h   on gus-macbook-pro
task-ac2b  Port the stats page                          working  on jeremys-mac-studio
task-ffb6  Fix the flaky keeper take-back restart test  idle     idle <1m  on gus-macbook-pro

Shelf
task-7804  Reload changed images in markdown            stopped  on jeremys-mac-studio
```

With a machine away, its rows keep their last known state and say when it was last seen: `on jeremys-mac-studio, away (seen 5m ago)`. A task picked meanwhile says `starts when its machine is back`.

An empty Desk says so under its heading (`(empty)`); with a QUERY, a heading with no match is left out, and nothing matching says `no task matches "QUERY"`.

## 2. Rows

- **Columns:** the task's ID (shortened, [task IDs](task-ids.md)), its name, its STATE, then a tail of what else matters, in this order: its agent, its repo, why it didn't start or what it waits for, how long its agent has been idle, its machine.
- **No column headings, no WHERE column:** the Desk and Shelf headings say where.
- **Agent only when it isn't the default:** a row whose agent isn't `tasks.agent` ([choosing the agent](tasks.md#6-choosing-the-agent)) names it (`codex`); a row on the default says nothing.
- **Repo only when it isn't the caller's:** never on the default list; with `--all`, a row of another repo shows its folder (`~/work/kmux`).
- **What it waits for, by name:** a blocked row says `waits for "NAME"`, several separated by commas, each by its ID instead when it has no name.
- **How long its agent has been idle:** Desk rows only (`idle 2h`, or `waiting 5m` when it asks you something), nothing while it works ([Desk view §6](desk-view.md#6-how-long-the-agent-has-been-idle)). A Shelf row doesn't say when it was made.
- **Why it didn't start:** a picked task whose start failed stays on the Desk and says `didn't start: WHY`.
- **Order:** oldest first, on the Desk and the Shelf, by when each task was made, ties by ID, so it's the same on every machine. Making a task active changes one app's strip ([the app and the Desk §2](app-desk.md#2-rules)), never the list.
- **Machine:** every row, last, once you have more than one machine; none with only one.

## 3. STATE

```mermaid
flowchart TD
    A{setting up, tearing down or a script failed?} -- yes --> S[that, as now]
    A -- no --> B{running and working or needs you?}
    B -- yes --> W[working / needs you]
    B -- no --> M{branch in main, with commits of its own?}
    M -- yes --> MERGED[merged]
    M -- no --> R{a message to the planner not yet handed over?}
    R -- yes --> REPLIED[replied]
    R -- no --> O[blocked / stopped / idle / …]
```

- **`merged`:** the task's worktree has moved past the commit it started from (`kanna-base`, [task scripts](task-scripts.md)), and that commit is in the repo's main checkout's `HEAD` (`git merge-base --is-ancestor`), so the branch has nothing main lacks. A worktree too old to have `kanna-base` counts as moved when its `HEAD` reflog has a commit. A task with no worktree yet, or no commit, is never `merged`. Uncommitted changes don't count: what the planner needs is whether the work is in main.
- **`replied`:** the task sent the planner a message ([agent messaging](agent-messaging.md)) that hasn't been handed to it yet. The planner gets it at the end of its turn; until then the list says the task has something to say.
- **Working and needs you win:** a merged task that's still working says `working`, so it's never read as finished too early.

## 4. Which tasks

- **The caller's repo by default:** the repo the CLI runs in (its git common dir, as `kanna task new` finds it). Outside a git repo, every repo's.
- **`--all`:** every repo's, as the list was before.
- **QUERY** filters as before ([Shelf search](shelf-search.md#cli)).
- **`--include-done`:** done tasks too, from `kanna.db` ([database](database.md)), with `done` and `doneAt` in `--json`. With QUERY, every done task that matches; without it, only the 5 done last, and `moreDone` in `--json` says how many are left out: every task ever made would swamp an agent's context. A task that left this machine and still runs on another ([moved](task-transfer.md), granted or taken over) is on the Desk or the Shelf with its machine, not under Done. Once its record says it's done it joins Done, at the time its record says.

## 5. --json

The same object as before, filtered the same way (the caller's repo unless `--all`), with new fields:

| Field | On | Is |
|---|---|---|
| `merged` | each Shelf task and Desk task | `true` when STATE says `merged` |
| `replied` | each Shelf task and Desk task | `true` when a message to the planner waits |
| `agent` | the reply | the default agent (`tasks.agent`) of the caller's repo |
| `repo` | each Desk task | its repo, as Shelf tasks have |
| `idleSince` | each Desk task | when its agent stopped working or began to wait for you, in seconds since 1970 by the clock of the machine that runs it; null while it works or when it never ran a turn |
| `machine`, `here`, `state` | each task | its machine, whether that's this one, and its state there |
| `awaySince`, `starts`, `why` | each task | when its machine was last seen, if it's away; whether it starts when that machine is back; why its start failed |
| `task` | each Desk task | its task ID. A Desk task here has its pane as `id`; one elsewhere its task ID |
| `merging` | the reply | the tasks in the merge queue |
| `projects` | the reply | each project's `desk`, `shelf`, `merging`, `count`, `limit` and `left` ([the app and the Desk §3](app-desk.md#3-commands)) |

`tasks` is the Desk and `shelf` the Shelf, wherever the tasks run.

## 6. How it's built

```mermaid
sequenceDiagram
    participant CLI as kanna task list
    participant D as daemon tasks
    CLI->>D: tasks list {repo, merged: true}
    D->>D: git per worktree, on a thread
    D->>D: desk::view over the records, with every machine's live states
    D-->>CLI: projects (desk, merging, shelf), machines, agent
    CLI->>CLI: print
```

- **The daemon works out `merged`,** since it knows each task's worktree and runs where the repo is, also for a task on another machine. It does it only when asked (`merged: true`: the CLI's other `tasks list` calls, for IDs, don't), on a thread of its own, one thread per worktree, so the list isn't held up by git.
- **`replied`** is read from the messages not yet delivered whose recipient is `planner`.
- **One reader:** `desk::view` gives the Desk, the merge queue's tasks and the Shelf from the records ([one Desk §8](one-desk.md#8-how-its-built)).
- **States from elsewhere:** each machine sends its tasks' live states with every sync, and the others keep the last ones, so a machine that's away still shows what was last known. Each task's `status` and `idleSince` are among them, so the list asks no machine anything.

**Tested** by `commands/task.rs`'s `list_tests` (the layout, the agent and repo only where they differ, waits by name), `task_scripts.rs`'s `a_worktree_is_merged_once_its_own_commits_are_in_main`, `tests/cli.rs` (the caller's repo, `--all`, QUERY), `machines_desk.rs` (two daemons: the same list on both, and with one away), and e2e `task_shelf` (a Desk task reads `replied` while its message to the planner waits, stays so after an unmerged commit, then `merged` once main merges it, and `--json` says `merged`).

## 7. Rejected

- **A `merged` check in the CLI:** the CLI may talk to another machine's Kanna, whose worktrees it can't see.
- **`merged` for any branch that's an ancestor of main:** a task that has started but not committed is one too, and would read as finished.
- **Column headings and a WHERE column under the section headings:** they repeated what the headings say.
- **Asking the app for its Desk:** `task list` would then need the app running, and it isn't on a machine that only runs tasks.
