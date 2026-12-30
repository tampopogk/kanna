# Desk

**Status:** built; one per project across your machines since [one Desk](one-desk.md) · **Mockup:** [`references/mockups/desk.html`](../../references/mockups/desk.html) · **Builds on:** [docked pane](docked-pane.md), [planning agent](planning-agent.md), [agent status](agent-status.md), [doc markup](doc-markup.md) · **See also:** [Desk view](desk-view.md), [the app and the Desk](app-desk.md) · **From:** kanna v3's Desk and Shelf (its look), laid out like a chat app's work view: one conversation, tabbed documents beside it

The **Desk** is Kanna's window for working with an agent. It holds up to three of a project's **tasks**, the same three on all your machines ([one Desk](one-desk.md)), and each Mac has one of them **active**: the active task's agent terminal is docked on the left as the single chat, and everything the task opens (docs, pages, images, other terminals) shows as tabs on the right. The **strip** along the bottom lists the Desk's other tasks, their agents still running, and makes one active with a click. **⌘.** toggles to the **Desk view**: the window's **planning agent**, where you make and manage tasks by talking to it, beside the Desk's tasks and the **Shelf** ([Desk view](desk-view.md)).

![A Desk: the active task's agent docked on the left, its docs as tabs on the right, the strip below with a task that needs you](desk.png)

## Contents

1. [Tasks](#1-tasks)
2. [The active task](#2-the-active-task)
3. [The Desk's tasks](#3-the-desks-tasks)
4. [The Desk view](#4-the-desk-view)
5. [CLI](#5-cli)
6. [How it's built](#6-how-its-built)
7. [Rejected](#7-rejected)
8. [Open questions](#8-open-questions)
9. [Glossary](#9-glossary)

## 1. Tasks

A task is what a Desk holds: an agent in the window's [docked pane](docked-pane.md), and the window's tabs.

```mermaid
stateDiagram-v2
    direction LR
    Shelf: on the Shelf
    Desk: on the Desk
    [*] --> Shelf: kanna task new
    Shelf --> Desk: pick (Move to Desk)
    Desk --> Shelf: shelve (Move to Shelf)
    state Desk {
        direction LR
        Waiting: not active
        Active: active
        Waiting --> Active: activate
        Active --> Waiting: another made active
    }
    Desk --> [*]: Done
    Shelf --> [*]: Done
```

- **A window with a docked pane is a Desk**; its contents are its active task. Tasks come from the Shelf ([tasks](tasks.md)); File → New Desk (⌘N) opens another Desk window, in `~`, for another project.
- **⌘. doesn't move a task**: it toggles the window between the active task and the Desk view, and the task stays active ([Desk view §2](desk-view.md#2--and-pull-back)).
- **Its name** is the docked pane's name, else its terminal's title. **Its folder and branch** are the docked pane's working directory and that folder's git branch, shown, never changed.
- **Done** closes the task's panes, ending its agent and terminals.
- **A task belongs to a project**: the git repository its folder is in (else the folder), and a Desk holds only its project's tasks; a Desk's project is its planning terminal's ([a Desk's project](desk-project.md)). Making and naming tasks: [tasks](tasks.md).

## 2. The active task

```mermaid
flowchart LR
    A["agent: the docked pane<br/>(the chat)"] --- D["docs: the window's tabs<br/>doc · page · image · terminal"]
```

- **One active task per Desk.** Making a task active (click, ⌘1, ⌘2, `kanna task activate`) leaves the one active before on the Desk, not active. If the task is already on another Desk window, that window comes to the front and nothing moves. Closing a Desk window leaves its tasks on the Desk, none active.
- **The agent pane** is the agent's terminal, untouched, under a header with Park (pictured above; it shows the Desk view). The header leaves out the task's name (the title bar shows it) and its [status](agent-status.md) (the agent is in view; the strip shows the others'). It's the only chat: you talk to the agent there, and doc comments arrive there ([doc markup](doc-markup.md)). Its width is the task's: it comes back with the task, whichever Desk it's made active on.
- **Docs are the window's tabs.** Each is an ordinary tab: markdown (with comments), a web page, an image, video or PDF (shown in a web pane), or a terminal (tests, a server), and a tab can hold splits.
  - **What opens a tab:** the agent running `kanna open md|web FILE` from its pane, a markdown link, or **+**.
  - Opening a file that's already open shows its tab.
- **The title bar** (top) shows the project's name and the active task's title, `kanna — Fix login` (or `kanna — Desk`, in the Desk view) ([window titles](window-titles.md)).
- **Plain windows stay** exactly as now, so every kmux behaviour is unchanged.

## 3. The Desk's tasks

- **The strip** (pictured above) holds the Desk's tasks other than the active one, in key order, ⌘1 first ([Desk view](desk-view.md#2--and-pull-back)), so the order changes as you switch tasks. A task's key shows on hover; its time, [how long its agent has been idle](desk-view.md#6-how-long-the-agent-has-been-idle), stays current. "⌘. Desk" shows the Desk view when clicked.
- **Its items arriving, leaving or changing place** move briefly: [task row animation](task-row-animation.md).
- **A narrower strip gives way in this order**, each title in proportion to its length, down to a short floor:

  ![The strip at four widths: everything fits; titles truncate; the Shelf's count goes; the times go. ⌘. Desk stays](strip-narrow.png)

- **Click to make active:** the clicked task becomes active and the one before stays on the Desk. **⌘1** and **⌘2** make the Desk's other tasks active the same way, chosen by recency, not by place: ⌘1 the one left last (a stack), ⌘2 the one left longest ago. So ⌘1 twice goes back where you were, and ⌘2 again cycles through the Desk, whatever its number of tasks: through all three, or back and forth between two (the same task as ⌘1). ⌘3 does nothing. They're in the Task menu (Desk Task 1, 2). No key goes to a task that needs you: its amber dot shows it where it is.
- **At most three tasks per project on the Desk,** active or not, running or stopped, all your machines together ([one Desk](one-desk.md)). Moving a fourth to the Desk is refused ("Desk full") and changes nothing, until one goes back to the Shelf or is Done; any number run on the Shelf ([tasks](tasks.md#5-stop-done-or-back-to-the-shelf)). Two machines that each picked while apart can go over: all of them stay, the count says `4 of 3`, and the next pick is refused until there's room.
- **The refusal speaks the app's language in the app.** Wherever the app moves a task to the Desk (clicking a Shelf row, ↩ on one ([Desk view keys](desk-keys.md)), clicking a Shelf task's [toast](toasts.md#what-a-click-shows)), a full Desk puts this in [the Desk view's note](desk-note.md): "The Desk is full: move a task to the Shelf first (drag it, or ⇧⌘⌫ on its row)." Both ways work on any Desk task ([drag to the Shelf](desk-row-shelve.md), [Desk view keys](desk-keys.md)). No repo path and no command: the app knows the refusal by its code, `task_limit`, and writes its own words. The CLI keeps the daemon's message, which names the repo and the command: "REPO has 3 tasks on the Desk: move one to the Shelf with `kanna task shelve TASK` first" (`move 2 to the Shelf` when the Desk is over). The phone offers a Desk task to move instead ([phone Shelf](mobile-shelf.md)).
- **A task on another machine** is a row like any other: opening it brings its agent and tabs over the link ([one Desk §4](one-desk.md#4-opening-a-task-that-runs-elsewhere)).
- **Not active means hidden, not stopped.** Its terminals keep running in the daemon, and its tabs, the shown one, focus, [zoom](zoom.md) and scroll positions come back as they were.
- **The Desk view has its own zoom.** ⇧⌘↩ on it zooms the planner, and it stays zoomed (or not) whatever the tasks do:

  | Task zoomed | ⌘. | Desk view, zoomed earlier | ⌘. |
  |---|---|---|---|
  | ![The task's log fills the window](zoom-desk-task.png) | → | ![The planner fills the window](zoom-desk-planner.png) | → back to the task, zoomed |

## 4. The Desk view

The Desk view (pictured in [Desk view](desk-view.md)) shows the window's planning terminal, where you run your planning agent, docked on the left ([planning agent](planning-agent.md)), and on the right the Desk's tasks (oldest first, the active one in its place) above the Shelf, live, under a short encouraging line. What ⌘. does there and how its tasks are numbered: [Desk view §2](desk-view.md#2--and-pull-back).

- **⌘F searches the Shelf** ([Shelf search](shelf-search.md)). A blocked Shelf task shows what it waits for and can't be moved to the Desk ([blocked tasks](task-dependencies.md)). Shelf tasks run by themselves, and their rows don't show how far they got ([Shelf runners](shelf-runners.md)).
- **It holds no tabs but the fixed Desk, Machines, [Builds](build-queue.md#3-the-builds-tab), Stats, [Schedules](schedules-tab.md) and [Merge queue](merge-queue-tab.md)** ([machine links §5](machine-links.md#5-paths-the-machines-tab-and-offline)), which the active task doesn't have: New Tab and the splits are off, and a pane opened onto it gets a plain window of its own ([planning agent](planning-agent.md#1-when-it-shows)).

## 5. CLI

| Command | Does |
|---|---|
| `kanna task list [QUERY] [--all]` | The caller's repo's tasks, the same on every machine: the Desk's under a Desk heading with its count, then the Shelf's: ID, name, state (`merged` once its branch is in main, `replied` while its message to the planner waits), and only what else matters: an agent other than the default, what it waits for by name, how long a Desk task's agent has been idle, its machine once you have more than one; `--all` every repo's, naming the others' ([task list](task-list.md)); QUERY filters by name and first message |
| `kanna task activate ID` | Make a Desk task active and show it: on the caller's Desk if it's on the task's project, else on a Desk on its project, else a new one (relayed to the app; [the CLI acts on its caller](cli-caller.md)) |
| `kanna task park [ID]` | ⌘.: show the Desk view of the task's Desk (default: the caller's own; outside a Kanna terminal ID is needed); the task stays active (relayed to the app) |
| `kanna task done ID` | End a task: close its panes |
| `kanna task new`, `start`, `stop`, `pick`, `shelve`, `name` | Make, run, stop, move and name tasks: [tasks](tasks.md#7-cli) |

```text
$ kanna task list
Desk · 2 of 3
task-66b7  Crash capture and restart                    merged   idle 3h   on gus-macbook-pro
task-ffb6  Fix the flaky keeper take-back restart test  idle     idle <1m  on jeremys-mac-studio

Shelf
task-9387  Agent permission prompts setting             replied  on jeremys-mac-studio
task-3300  Desks are windows to ⌘` and the CLI          blocked  waits for "Next Window skips minimized windows"  on gus-macbook-pro
```

A task's workspace has an ID of its own (ws-3), and commands take it, the task's ID or the task's docked pane. Run from a task's terminal, `park` and `done` mean that task, and `kanna open` without a placement opens a new tab in the task's workspace, on its Desk or, while it isn't active or is on the Shelf, among its hidden tabs; with `--tab`, `--split` or `--size` it opens there too, never in the front window, and `--window new` opens a window of the task's ([presenting](presenting.md#3-how-its-built), [workspaces](workspaces.md#3-commands-target-and-reply)). `done` leaves its Desk with no task active.

## 6. How it's built

```mermaid
flowchart TB
    subgraph APP["app process"]
        C["1 · Desk chrome<br/>title bar · agent header · strip"]
        R["2 · its Desk windows<br/>which workspace each shows"]
    end
    subgraph D["daemon process"]
        WS["3 · workspaces<br/>dock · tabs · windows · where"]
    end
    CLIP["kanna task activate, park"]
    CLIP -->|"socket, relayed"| R
    C --> R
    R -->|"socket: subscribes"| WS
    classDef ours fill:#2f6f4f,stroke:#6fcf97,color:#ffffff
    classDef client fill:#6b4f2f,stroke:#e0a960,color:#ffffff
    class C,R,WS ours
    class CLIP client
```

- **The daemon keeps workspaces** (a task's dock with its width, its tabs, its windows, where it is), saved in `kanna.db` ([layout](layout.md), [workspaces](workspaces.md)). Nothing there knows about Desk windows; which tasks are on the Desk is in their [replicated records](machine-tasks.md#1-the-replicated-shelf).
- **The app keeps its Desk windows** ([the app and the Desk](app-desk.md)): which workspace each shows, its project and planner, its active task, and when each task was last active there. It draws a Desk window from the workspace it shows: the dock on the left, the tabs on the right.
- **Making a task active, or showing the Desk view,** changes only which workspace the Desk shows; the panes keep their IDs, and their terminals never notice. The workspace keeps its focus and zoom, and the planner its own ([zoom](zoom.md#4-how-its-built)).
- **The planning terminal is the Desk's planner**: a workspace with no task, shown on the left only in the Desk view. The app asks the daemon for one (the internal `tasks` command's `plan`) when a Desk shows the Desk view and has none; the daemon makes its command and opens it with the `planner` placement.
- **`kanna task activate` and `park`** are relayed to the app by the daemon (the `desk` command's `activate` and `park`), which starts the app if it's closed.

## 7. Rejected

- **The planning terminal's alternatives:** [planning agent](planning-agent.md#6-rejected).

## 8. Open questions

1. Making tasks, and what a task is: [tasks](tasks.md).

## 9. Glossary

| Term | Meaning |
|---|---|
| **Task** | What a Desk holds: an agent in its docked pane, and its tabs |
| **Desk** | A project's up to three tasks you're working on, the same on all your machines, and the window an app shows them in |
| **Active task** | The Desk task shown with its agent and tabs; stays active while the Desk view shows |
| **Desk view** | The planning agent, the Desk's tasks and the Shelf, in the Desk window ([Desk view](desk-view.md)) |
| **Strip** | The line under the active task |
| **Shelf** | A project's tasks Kanna has brought in, waiting, off the Desk ([tasks](tasks.md#3-the-shelf)) |
| **Agent pane** | The docked pane where the task's agent runs: the Desk's one chat |
| **Planning agent** | The Desk's own agent (its planner), docked in the Desk view; not a task |
| **Docs** | The task's tabs: everything it has open besides the agent |
