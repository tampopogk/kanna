# Desk view

**Status:** built · **Mockup:** [`references/mockups/desk-view.html`](../../references/mockups/desk-view.html) · **Changes:** [desk](desk.md), [tasks](tasks.md), [the app and the Desk](app-desk.md) and the specs below · **See also:** [one Desk](one-desk.md)

Kanna's task words say where a task is from the user's side. The **Desk** holds up to three of a project's tasks, the same on [all your machines](one-desk.md), one of them **active** on each Mac. The **Shelf** holds the tasks Kanna has brought in that wait, run a few at a time in the background. The **Desk view** shows the planning agent, the Desk's tasks and the Shelf; **⌘.** toggles between it and the active task. Only the names changed, and ⌘., which became a toggle: layouts, limits and what each view shows stayed as they were.

| Desk view | The active task |
|---|---|
| ![The Desk view: the planning agent on the left; the Desk's tasks oldest first, the active one highlighted in its place, a hovered row showing ⌘2, and the Shelf below](desk-view.png) | ![The active task: its agent docked, its tabs, and the strip below, one task hovered to show its key](desk-view-task.png) |

*(From the mockup: `#picture-desk&hover=p3` and `#picture-needs&hover=p3`.)*

## Contents

1. [Old and new names](#1-old-and-new-names)
2. [⌘. and "pull back"](#2--and-pull-back)
3. [CLI verbs](#3-cli-verbs)
4. [Where each name appears](#4-where-each-name-appears)
5. [Internal names](#5-internal-names)
6. [How long the agent has been idle](#6-how-long-the-agent-has-been-idle)
7. [Glossary](#7-glossary)

## 1. Old and new names

| Old | New |
|---|---|
| Backlog | Shelf |
| the Shelf (strip and full page), "on the Shelf" | the Desk's tasks, "on the Desk" |
| the empty Desk / Shelf view, title bar "Shelf" | Desk view, title bar "Desk" |
| Park (⌘.), pull / click to swap | ⌘. toggle (`park`); make a task active (`activate`) |
| Move to Shelf / Move to Backlog | Move to Desk / Move to Shelf |
| "Shelf full" | "Desk full" |
| "parked 12m" (strip, rows, `task list`) | "12m ago": since it was last active; later "idle 12m": since its agent went idle ([§6](#6-how-long-the-agent-has-been-idle)) |
| Pull Shelf Task 1 … 3 (⌘1 … ⌘3) | Desk Task 1, 2 (⌘1, ⌘2); ⌘3 does nothing |
| `backlog.runners` | `shelf.runners` (`backlog.runners` still read) |
| "Desk" (the window, File → New Desk ⌘N) | unchanged |

## 2. ⌘. and "pull back"

```mermaid
stateDiagram-v2
    direction LR
    TaskView: the active task
    DeskView: the Desk view
    TaskView --> DeskView: ⌘. (it stays active)
    DeskView --> TaskView: ⌘. · click it · ⌘1 ⌘2
    TaskView --> DeskView: Done · Move to Shelf (no task active)
```

- **⌘. toggles.** From the active task it shows the Desk view, on the tab it showed last ([the Desk view's tab](desk-view-tab.md)); the task stays active and running, its tabs, focus and zoom as they were. From the Desk view it shows the active task again. Task menu: **Show Desk** / **Show Active Task** (⌘.), named for where it goes.
- **"Pull back the task parked last" becomes "the active task".** With none active (it was Done or moved to the Shelf), ⌘. makes the Desk's ⌘1 task active: the one left last. That was the old "task parked last", so the key does what it did.
- **Making a task active** (click, ⌘1, ⌘2, `kanna task activate`) leaves the one active before on the Desk, not active, as pulling parked it before. It counts as left then, even when the Desk view was showing, so it becomes ⌘1.
- **The Desk's tasks are listed oldest first**, by when each task was made, as the Shelf sorts ([tasks](tasks.md)), whichever machine runs them, so the order is the same on every Mac. The heading counts them, `2 of 3 tasks`. The active task stays in its place in that order; only its row's highlight marks it. A task that needs you stays in its place too: its status dot shows it.
- **A row names its task's machine** (`working · on jeremys-mac-studio · claude · fix-login`), on the Desk and the Shelf, once you have more than one machine. With that machine away, the row says since when and the last known state: `offline since 14:02 · was working · on jeremys-mac-studio`. A picked task that didn't start says why.
- **⌘1 and ⌘2 pick among the Desk's tasks other than the active one** by recency, not by place: ⌘1 the one left most recently, ⌘2 the one left longest ago. ⌘1 pressed again goes back to the task you came from; ⌘2 pressed again cycles through the Desk whatever its number of tasks: through all three, or, with two, back and forth (with one other task ⌘1 and ⌘2 both go to it). With no task active they work the same over the Desk's tasks. Those two cover a full Desk, so there's no ⌘3. The Task menu has Desk Task 1 and 2, each enabled whenever its key does something.
- **A task shows the key that's uniquely its own,** the same in the strip and in the Desk view: ⌘1 on the task left last, ⌘2 on the one left longest ago when that's another task. With two tasks the other shows ⌘1; with no task active and three on the Desk, the middle one has no key. The Desk view's rows are oldest first, so their keys aren't in numeric order there.
- **Hover hints.** A row shows its hint only while hovered or selected: "⌘N · Make active →", or the active task's "⌘. · Back to it", beside the keys of [the Desk view's selection](desk-keys.md).
- **The keyboard:** ⌘F selects a row, ↑ ↓ move over the Desk's rows and the Shelf's, ↩ picks or makes active, ⇧⌘⌫ moves to the Shelf ([Desk view keys](desk-keys.md)).
- **The strip** (pictured above) goes in key order: the ⌘1 task, then ⌘2, then any task with no key. So it reorders as you switch tasks, and only then: a task that needs you keeps its place and its key. A task's key shows on hover ([Desk](desk.md#3-the-desks-tasks)).
- **Dragging a Desk row onto the Shelf** moves that task there as it is: [Drag a Desk task to the Shelf](desk-row-shelve.md).
- **A running Shelf task's row** shows its status: [Shelf row status](shelf-row-status.md).
- **Rows arriving, leaving or changing place** move briefly: [task row animation](task-row-animation.md).
- **The agent header's Park button** stays, with the tooltip "Desk view (⌘.)".
- **The encouraging line** moves on each time the Desk view shows (before: each time the Desk was cleared).
- **Closing a Desk window** leaves its tasks on the Desk, none active (before: it parked its task).
- **How the order is built.** The `tasks` notice from this Mac's daemon has each project's Desk and Shelf under `projects`, oldest first by the records' births, ties by task ID ([the app and the Desk §3](app-desk.md#3-commands)). The app lists rows in that order, and strip items in key order, and numbers keys from its own record of which task was left last on this Mac (`KannaWindows/DeskOrder.swift`; tested in `DeskOrderTests`, the daemon's `desk::tests` and e2e `desk_shelf`).

## 3. CLI verbs

| Old | New | Does |
|---|---|---|
| `kanna task shelve TASK` | `kanna task pick TASK` | Pick a task off the Shelf onto the Desk, starting it on its own machine if it's stopped; three per project, all machines together |
| `kanna task defer [TASK]` | `kanna task shelve [TASK]` | Desk → Shelf, as it is, running or stopped |
| `kanna task pull TASK` | `kanna task activate TASK` | Make a Desk task active and show it (relayed to the app) |
| `kanna task park [TASK]` | `kanna task park [TASK]` | ⌘.: show the Desk view of TASK's Desk; TASK stays active |

- **`defer` and `pull` stay as hidden aliases** (not in help or completion), so agents that loaded the old skills mid-conversation, and users' habits, keep working.
- **`shelve` changes meaning**, so it can't be an alias: run on a Shelf task (the old use) it's refused with "TASK is on the Shelf: `kanna task pick TASK` moves it to the Desk", and nothing moves.
- Everything else keeps its name; only the words change: `kanna task new` "added X to the Shelf of REPO", `start` "started X on the Shelf", `done` "took X off the Shelf", `task list`'s WHERE column `Desk` / `Shelf`.

## 4. Where each name appears

| Place | Files | What changes |
|---|---|---|
| App UI | `Windows/DeskView.swift` | strip: "N in backlog" → "N on the Shelf", "parked" → "ago", the "⌘. Desk" hint; Desk view: headers Shelf → Desk and Backlog → Shelf, "Nothing on the Shelf.", "Search the backlog", "No backlog task matches", "Move to Shelf", "Shelf full", "Pull →" → "Make active →", the cheer "Pull a task" |
| | `Windows/Desk.swift`, `WindowController.swift` | Park tooltip; title bar "Shelf" → "Desk"; the fixed tab "Shelf" (beside Machines) → "Desk" |
| | `Windows/Machines.swift` | "keep their places on the Shelf" → "on the Desk" |
| Menus | `Windows/Menus.swift` | Task menu: Park/Unpark → Show Desk / Show Active Task (⌘.), Move to Backlog → Move to Shelf, Pull Shelf Task N → Desk Task N; ⌘. becomes the toggle |
| Toasts | `Windows/Toasts.swift` | none visible; a click makes a Desk task active, or moves a Shelf task to the Desk |
| CLI help | `crates/kanna/src/commands/task.rs`, `workspace.rs`, `open.rs` | `task` summary, usage, notes, examples; `workspace` and `open` notes ("on a Desk, on the Shelf or in the backlog") |
| CLI output | `crates/kanna/src/commands/task.rs`, `workspace.rs` | `task list` WHERE and time; `task` replies (§3); workspace places "on the Shelf" → "on the Desk", "in the backlog" → "on the Shelf" |
| Errors | `crates/kanna-daemon/src/tasks.rs`, `AppDesk.swift`, `lib.rs` | "N tasks on the Shelf: move one to the backlog with `kanna task defer`", "isn't on this app's Shelf", "no backlog task", "isn't a task: … a Desk or the Shelf, or in the backlog" |
| Daemon log | `tasks.rs` | "runs in the backlog", "is on mac's Shelf" |
| Config | `schemas/config.schema.json`, `tasks.rs` `runners()`, `lib.rs` `CONFIG_HELP` | `shelf.runners`, described as the Shelf's; `backlog.runners` stays in the schema marked as the old name and is read when `shelf.runners` isn't set in that file; the planning terminal's description |
| Planner script | `Resources/planner.sh` | nothing user-visible (it sends the internal `tasks` command) |
| Skills | `.agents/kanna-skills`: kanna-tasks (27), kanna-planning (23), kanna-new-project (4), kanna-quiz (1), kanna-explain (1), README (3) | every Shelf/backlog/shelve/park/pull/defer; the planning skill's description. A subtree: push upstream after merge |
| Repo | `AGENTS.md` | "The Desk, Shelf and focus": stays right as words; reread |
| Specs | 52 files (`rg -il 'backlog\|shelf\|park\|pull' docs/specs`) | desk, tasks, app-desk, shelf-runners, shelf-search, menus, settings, cli, planning-agent, task-dependencies, zoom, toasts, workspaces, workspace-list, presenting, machine-*, quiz and the rest the grep finds; screenshots desk.png, desk-empty.png, zoom-desk-*.png, shelf-search*.png, task-blocked.png |
| Spec files | renamed | `backlog-runners.md` → [`shelf-runners.md`](shelf-runners.md), `backlog-search.md` → [`shelf-search.md`](shelf-search.md) (and its pictures), `shelve-latency.md` → [`move-to-desk-latency.md`](move-to-desk-latency.md); links updated |
| Mockups | `desk.html`, `blocked-tasks.html`, `toasts.html`, `task-scripts.html`, `quiz.html`, `doc-markup.html`, `diff.html`, `page-marks.html`, `fleet.html` | their visible words; `desk.html` keeps its own scenes (planner, recent projects) and points to `desk-view.html` for the Desk view |
| e2e | `scripts/e2e-kanna.sh` | the checks of words, and the scenario names: `desk_shelf` → `desk_tasks`, `desk_backlog` → `desk_shelf`, `backlog_and_back` → `shelf_and_back`, `move_to_backlog` → `move_to_shelf`, `task_backlog` → `task_shelf`, `backlog_rename` → `shelf_rename`, `backlog_runners` → `shelf_runners`, `backlog_search` → `shelf_search`, `shelf_times` → `desk_times`, `shelf_zoom` → `desk_zoom`, `shelve_at_once` → `pick_at_once` |
| Not changed | `README.md` ("git pull") | |

## 5. Internal names

**Done:** the code, `kanna.db`, the app–daemon protocol (version 2), `--json`, `debug.*` keys and Perf spans now use the same words as the UI: `desk` for the Desk's tasks, `shelf` for the Shelf, `leftAt` for when a task was last active, `activate` for making it active. [Internal names](internal-names.md) has the mapping and how older data is read.

## 6. How long the agent has been idle

A Desk task's time counts from when its agent stopped working, so it says how long finished work, or a question, has been waiting for you. Before, it counted from when the task was last active (`leftAt`): when you switched away from it, or when it was moved to the Desk. Switching to a task and back reset it, whatever its agent had done.

| Before: since you left the task | After: since its agent stopped |
|---|---|
| ![Desk rows: needs you, 30m ago; working; idle, 12m ago](desk-row-time-before.png) | ![The same rows: needs you 5m; working; idle 40m](desk-row-time-after.png) |

*(From the mockup: `#picture-desk-needs`, before and after the change.)*

| The task's agent | Desk row | Strip | `kanna task list`, after STATE |
|---|---|---|---|
| Working | `working` | `working` | nothing: STATE says `working` |
| Idle since its turn ended | `idle 2h` | `idle 2h` | `idle 2h` |
| Asking you something | `needs you 5m` | `needs you 5m` | `waiting 5m` |
| Stopped | `stopped, idle 2h` | `idle 2h` | `idle 2h` |
| Never ran a turn, or reports no status | no time | no time | no time |
| On a machine that's offline | `offline since 14:02 · was idle · …` | `offline` | the last known STATE |

- **The active task's row** in the Desk view has the time too: it's the agent's, not yours. Under a minute is `<1m`.
- **From the rows the daemon keeps already:** the `status`, `stopped` and `started` rows of `task_events` that [task agent stats](agent-stats.md#2-recording) reads. `Db::agent_since` folds them from the last `working`, so the time outlives a restart of the daemon or the app, and nothing new is stored.
- **A stop isn't a turn's end:** a task stopped while idle keeps its time, and so does its agent when it starts again and reports idle, until it works. One stopped or killed mid-turn counts from then.
- **A question's time** is when it was asked. When a [run](software-factory.md) is what asks you, its task shows `needs you` with no time: the agent's own rows don't say when the run asked.
- **By the clock of the machine that runs the task:** its daemon sends `idleSince` (seconds since 1970, null while working) among each task's live states, which every sync carries to your other machines, again at each change of status. So a link that drops and comes back doesn't move it, and neither the app nor `kanna task list` asks another machine for it. Two machines whose clocks differ are off by that much; a time in the future reads as `<1m`.
- **The phone** shows the same time beside idle, needs you and stopped ([phone Shelf](mobile-shelf.md#1-the-list-and-a-task)).
- **`leftAt` is still kept,** for order only: ⌘1 and ⌘2 and the strip, each Mac's own. The Desk view and `kanna task list` go by when each task was made, and use neither time.

**Tested** by `AgentRestTests` (the words), `db.rs`'s `an_agent_s_time_is_its_turn_s_end_or_its_question_s_start_and_survives_a_stop`, `commands/task.rs`'s `a_desk_row_says_how_long_…`, `machines_shelf.rs` (mbp's list has the Studio's own time) and e2e `desk_times` (looking at the task doesn't move it; working, a question, a stop).

## 7. Glossary

| Term | Meaning |
|---|---|
| **Desk** | A project's up to three tasks you're working on, the same on all your machines, and the window an app shows them in |
| **Active task** | The Desk task shown with its agent and tabs; stays active while the Desk view shows |
| **Desk view** | The planning agent, the Desk's tasks and the Shelf, in the Desk window |
| **Strip** | The line under the active task |
| **Shelf** | A project's tasks Kanna has brought in, waiting; `shelf.runners` of them run at once |
