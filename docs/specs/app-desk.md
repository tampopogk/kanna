# The app and the Desk

**Status:** built · **Changes:** [presentation layers](presentation-layers.md), [Desk](desk.md), [tasks](tasks.md), [planning terminal](planning-agent.md), [database](database.md), [workspaces](workspaces.md) · **Builds on:** [one Desk](one-desk.md), [presentation layers](presentation-layers.md)

A project has [one Desk](one-desk.md), shared by all your machines. The daemons keep it: which tasks are on it is in each task's replicated record. An app keeps only how it shows the Desk: its **Desk windows**, which task is active in each, and when each task was last active there. So making a task active on one Mac changes nothing on another.

## Contents

1. [Who keeps what](#1-who-keeps-what)
2. [Rules](#2-rules)
3. [Commands](#3-commands)
4. [How it's built](#4-how-its-built)
5. [Rejected](#5-rejected)

## 1. Who keeps what

```mermaid
flowchart TB
    subgraph CLIP["CLI processes"]
        CLI["kanna CLI, agents"]
    end
    subgraph M["Mac app process"]
        DESK["1 · its Desk windows<br/>the active task · the Desk view<br/>last active"]
    end
    subgraph D["daemon process"]
        WS["2 · workspaces<br/>a task's dock, tabs, windows<br/>a Desk window's planner"]
        B["3 · task records<br/>desk::view: the Desk, the Shelf"]
    end
    subgraph P["your other machines' daemons"]
        PB["3 · the same records"]
    end
    CLI -->|"socket: task pick, shelve"| B
    CLI -->|"socket, relayed: task activate, park, kanna PATH"| DESK
    DESK -->|"socket: pick, shelve"| B
    B -->|"socket: tasks notice, projects"| DESK
    DESK -->|"socket: subscribes"| WS
    B <-->|"iroh: sync"| PB
    classDef ours fill:#2f6f4f,stroke:#6fcf97,color:#ffffff
    classDef client fill:#6b4f2f,stroke:#e0a960,color:#ffffff
    class DESK,WS,B,PB ours
    class CLI client
```

| What | Kept by | Saved in |
|---|---|---|
| Which tasks are on a project's Desk, and their order (oldest first) | every daemon, in the task's replicated record (`desk`) | `kanna.db`, `record_ops` |
| Every task a machine owns, running or stopped | its daemon | `kanna.db`, the task's row |
| A task's workspace: its agent docked, its tabs, its windows, focus, zoom | its machine's daemon | `kanna.db`, the layout |
| A Desk window's planner: its planning terminal, with its project | daemon, as a workspace with no task | `kanna.db`, the layout |
| When a task was last active on this Mac | the app | `app-state.json` |
| This app's Desk windows: each one's project, its active task, whether it shows the Desk view, its planner | the app | `app-state.json` |
| Which window is in front, and the front-to-back order ([physical layout](physical-layout.md)) | the app | `app-state.json` |

## 2. Rules

- **Picking and shelving are for every machine.** Move to Desk (`kanna task pick`) and Move to Shelf (`kanna task shelve`) go to the daemon of the machine you're on, whichever machine has the task ([one Desk §3](one-desk.md#3-pick-shelve-and-the-limit)). They need no app running.
- **A Desk holds three per project,** the active task included, all machines together. A pick past three is refused, and changes nothing.
- **[Shelf runners](shelf-runners.md) leave a Desk task alone:** they start and stop only Shelf tasks.
- **The active task and the Desk view are the app's.** Making a task active, showing the Desk view, and which Desk window shows what change nothing on another Mac, so two apps can show the same task, or different ones. The CLI's `task activate`, `task park` and `kanna PATH` are relayed to an app, which the CLI starts if none is running.
- **A task's windows show in an app while the task is active there,** and are hidden there otherwise; free windows show in every app.
- **A task that leaves the Desk while active** (shelved, done or merged) takes the app to its Desk view. When another machine did it, [the Desk view's note](desk-note.md) says what left and where.
- **A task never active on this Mac shows no time.**
- **A Desk window's planner is a workspace with no task,** its planning terminal docked, made when the app asks for a planning terminal (`tasks plan`) and closed when the app closes that Desk window. Its ID is the Desk window's, kept by the app.
- **A task reaches the Desk only from the Shelf,** with `kanna task pick` or Move to Desk; `open` docks nothing ([every task starts on the Shelf](tasks-start-on-the-shelf.md)). `kanna task activate` shows it.
- **Picking a task that is starting waits for it:** a pick that lands while a Shelf runner, a message or another `start` is making its worktree or opening its agent is on the Desk at once, and its reply waits until that start ends (or starts the task, if that start failed). The Shelf's Move to Desk, the phone's pick and `kanna task pick` straight after `kanna task new` all mean the same thing whether a runner got there first or not.
- **`activate`, `park` and `kanna PATH` reply with the Desk window's ID** (`d1`, `d2`, …, the app's own), as in `term-3 is active on d1`.
- **A Desk is a window to the CLI,** by that ID: the app tells its daemon its Desk windows and what each shows, and `--window d1` reaches the workspace it shows ([Desk windows](desk-windows.md)).
- **History records moves, not which task is active on the Desk:** a task's events keep `picked` (moved to the Desk) and `shelved` (moved to the Shelf); an older db's `pulled` and `parked` read as `activated` and `left`.

## 3. Commands

| Command | Does |
|---|---|
| `tasks pick {task, room?}` | Put a task on its project's Desk, starting it on its own machine if it's stopped: `kanna task pick`. `room` is a Desk task to shelve in the same write. Replies `{task, machine, starts}`, with `away` when another machine has the task, and `why` when a start failed here (the pick holds) |
| `tasks shelve {task}` | Take it off the Desk for every machine, running or stopped: `kanna task shelve` |
| `tasks list {repo?}`, the `tasks` notice | `projects`: each project's `desk`, `shelf` and `merging` rows, its `count` and `limit`, and `left`, the last 5 that left the Desk; the list also has `machines`, how many there are |
| `task activate {task}`, `task park {task?}`, `task desk {project, new?}` | Relayed to an app as `desk {action, …}`: for a task that runs here, the one you used last ([remote workspaces §2](remote-workspaces.md#2-which-app-answers)); for a task elsewhere, for `kanna PATH` and with no task, this machine's own ([app link §3](app-link.md#3-rules)), the daemon first turning a task's ID, workspace or any of its panes into its agent's pane; `no_app` without one (the CLI starts it) |
| `open {dock}`, `open {dock, shelf: true}` | A task's agent in a new workspace, on the Desk or on the Shelf; a docked pane never goes in a window |
| `open {planner: true, claim?}` | A Desk window's planner: a terminal in a workspace with no task, for the app `claim` names |
| `open {workspace: ws-N}` | Into that workspace's tabs, a planner's too; how the app opens into a Desk window |
| `desks {desks: [{id, planner, shows, project}]}` | The app's Desk windows and what each shows, so `--window d1` and `workspace list` reach them ([Desk windows](desk-windows.md)); not saved, cleared when the app goes away |
| layout `task {action: list}`, `find`, `hold`, `claim`, `planner` | The workspaces on the Desk; a task's agent and workspace; to the Shelf; to the Desk; which app has a planner |
| `layout` notice | Every workspace (`workspaces`: id, task, `where`, dock, tabs with their trees, focused, zoomed, windows), and the free and task windows (`windows`) |

**Refusals:** a pick gives `task_limit`, `blocked`, `queued`, `done`, `moving` (on its way to another machine), `ambiguous` (two machines made its ID), `not_here` (its `--on` leaves out the machine it's on) or `not_found`. A shelve of a task that isn't on the Desk gives `on_shelf` or `queued`. Name a task by its full ID: a pane's ID is its own machine's only.

## 4. How it's built

- **The daemon's layout has no Desk.** A workspace is a task's or a planner's; it isn't placed in a window. A window is free or a task's.
- **The Desk is read from the records** by `desk::view` (`crates/kanna-daemon/src/desk.rs`), so every machine with the same records has the same Desk ([one Desk §8](one-desk.md#8-how-its-built)).
- **The app composes a Desk window** from its own record of it and the workspace it shows: the docked agent on the left, the workspace's tabs on the right, the strip from `projects`; in the Desk view, the planner's terminal beside the Desk's tasks and the Shelf ([Desk view](desk-view.md)). The rows come from this Mac's own daemon; the workspace of a task elsewhere comes over [that machine's link](machine-links.md).
- **The app's identity** is `mac` on its own machine's daemon and its machine's name on another's. It names who has a planner, a quiz or a merge queue pane, never who has a task.
- **Upgrading:** a task that was on any app's Desk is on the project's one Desk.

## 5. Rejected

- **A Desk of its own for each app** (built, then replaced by [one Desk](one-desk.md)). A shared Desk was turned down at first: one app's Move to Desk would fill another's, and the limit would be everyone's. For one person on two Macs that is what's wanted.
- **The Desk's tasks kept only by the app:** the daemon couldn't tell a task someone is working on from an idle one, so runners would stop it, and another machine couldn't show it.
- **The active task in the daemon:** which Desk window shows which task is how one app presents its work.
