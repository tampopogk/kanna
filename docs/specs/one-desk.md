# One Desk

**Status:** built (approved by the user, 29 Dec 2026); the check by hand on two Macs ([10](#10-tests)) is the user's, still to do · **Code:** `crates/kanna-daemon/src/desk.rs` (the reader), `crates/kanna-daemon/src/tasks/desking.rs` (pick, shelve, acting on them) · **Tests:** `crates/kanna/tests/machines_desk.rs`, `crates/kanna/tests/machines_news.rs`, `scripts/e2e/machines.sh` (`one_desk_*`) · **Mockup:** [`references/mockups/one-desk.html`](../../references/mockups/one-desk.html) (two Macs that work: move tasks on either, cut the link, join it again) · **Builds on:** [tasks across machines](machine-tasks.md), [one link per machine](machine-links.md), [remote workspaces](remote-workspaces.md), [pane sizes](pane-sizes.md), [planner move](planner-move.md) · **Changes:** [each app's Desks](app-desk.md), [Desk](desk.md), [Desk view](desk-view.md), [Desks across machines](machines-app.md), [Desk news](desk-news.md), [phone Shelf](mobile-shelf.md) · **Beside:** [one merge queue](merge-queue-machines.md)

A project has **one Desk**, shared by all your machines: those signed in to your Kanna Cloud account and those you paired. It is one list, the same on every machine, and each row says which machine runs the task. Any machine can open any row.

**Why:** today each Mac has its own Desk of three. A task on the other Mac's Desk doesn't show here, and getting it here means a pick that takes it off the other Desk. You move between the MacBook Pro and the Studio, so you keep asking for tasks to be moved to where you are.

![The Desk view on both Macs: the same three tasks and the same Shelf, each row naming its machine](one-desk.png)

## Contents

1. [Decisions](#1-decisions)
2. [What is shared, and what is each Mac's](#2-what-is-shared-and-what-is-each-macs)
3. [Pick, shelve and the limit](#3-pick-shelve-and-the-limit)
4. [Opening a task that runs elsewhere](#4-opening-a-task-that-runs-elsewhere)
5. [Away, and two machines' edits](#5-away-and-two-machines-edits)
6. [The planner's Desk news](#6-the-planners-desk-news)
7. [A project on only one machine](#7-a-project-on-only-one-machine)
8. [How it's built](#8-how-its-built)
9. [Tasks this replaces](#9-tasks-this-replaces)
10. [Tests](#10-tests)
11. [Rejected](#11-rejected)

## 1. Decisions

| | Decided | The other choice |
|---|---|---|
| **The limit** | 3 per project, all machines together. It protects your attention, and a second Mac doesn't add any | 3 per machine added up, so 6 with two Macs |
| **Where a picked task runs** | where it already is; a pick never moves the work | a task that hasn't started starts on the Mac you picked it from |
| **Machine names** | on every row, once you have more than one machine. This reverses the [earlier review](machines-app.md#4-what-machines-3-should-copy), which kept them in tooltips | only on rows that run on another machine |

## 2. What is shared, and what is each Mac's

| | Whose | So |
|---|---|---|
| Which tasks are on the Desk, and their order (oldest first) | the project's | the same list everywhere |
| A task's tabs, the shown tab, focused pane and zoom | the task's, as today | you find it on the Studio as you left it on the MacBook Pro |
| The active task, and whether the window shows it or the Desk view | each Mac's | making a task active here changes nothing there |
| ⌘1, ⌘2 | each Mac's | they follow what you did on that Mac |
| How long a task's agent has been idle ("idle 12m") | the task's | the same on every machine, by the clock of the one that runs it ([Desk view §6](desk-view.md#6-how-long-the-agent-has-been-idle)) |
| Windows, their places and sizes, keyboard focus | each Mac's | as today |

![The MacBook Pro has Ink 2 active, which runs on the Studio; the Studio has another task active](one-desk-active.png)

- **Shelved or done while active on another Mac:** that Mac goes to its Desk view, with a [note](desk-note.md) saying what left and where it was done.
- **The Shelf** is one list already in the app. `kanna task list` now shows it as one too.

## 3. Pick, shelve and the limit

| Command | Means |
|---|---|
| `kanna task pick` (Move to Desk) | put the task on the project's Desk, and start it, on its own machine, if it's stopped |
| `kanna task shelve` (Move to Shelf) | take it off the Desk, for every machine. It keeps running or stays stopped |
| `kanna task activate`, `park` | what this Mac shows; the Desk doesn't change |
| `kanna task move TASK MACHINE` | run it on another machine: [task transfer](task-transfer.md), as today |

- **"Get that task on this Desk" needs no command.** If it's on the Desk, it's on this one.
- **A refused pick changes nothing.** Everything is checked before anything is written: the Desk is full, or the task is blocked, done or in the merge queue. Nothing has to leave another Desk first, so nothing can be left half done.
- **A start that fails after the pick** (a worktree conflict, say) leaves the task on the Desk, stopped, its row saying why.
- **A task that hasn't started** starts on the machine that owns it. If that machine has been away 2 minutes, this one takes the task over, by the [Shelf runners' rule](machine-tasks.md#2-owners-and-grants) and only where `--on` allows.
- **Leaving by itself:** a task that is done or handed to the merge queue is off the Desk on every machine. A failed merge puts it on the Shelf, as today.

`kanna task list` prints the same on every machine:

```text
$ kanna task list
Desk · 3 of 3
task-4d86  The merge pipeline says where a project merges  working    on gus-macbook-pro
task-7535  Ink 2: drawing in the doc panes                 needs you  on jeremys-mac-studio
task-3794  Phone pairing: stable ID, no accidental unpair  working    on jeremys-mac-studio

Shelf
task-59ac  Fix the flaky diff subscribe test               stopped    on gus-macbook-pro
```

## 4. Opening a task that runs elsewhere

- **Click its row.** The agent's terminal and its tabs come over the link, as they do now for a picked task: terminals, docs with their comments, code, diffs, files and dev servers. iOS panes still don't ([the audit](remote-workspaces.md#4-the-audit)).
- **The same task active on both Macs** shows the same tabs on both, and changing tab on one changes it on the other. A terminal takes the size of the Mac that last typed or scrolled in it ([pane sizes §3](pane-sizes.md#3-several-apps)).
- **What needs one Mac** (a toast, a screenshot, `kanna focus`) used to go to the Mac whose Desk had the task. Now it goes to the Mac you used last: first among those showing the task, else among all that are linked. Used means typed, scrolled, or brought Kanna to the front.

## 5. Away, and two machines' edits

Each machine keeps the whole Desk, so you can read and change it with the others away.

![jeremys-mac-studio is away: its tasks keep their rows, with their last known state; one was picked meanwhile](one-desk-away.png)

| While the task's machine is away | |
|---|---|
| Open it | its last view, marked stale, input off ([as today](machine-links.md#5-paths-the-machines-tab-and-offline)) |
| Shelve it | done here at once; its machine follows when it's back |
| Pick it | on the Desk at once; it starts when its machine is back |

**Two machines change the Desk while apart:**

- **Different tasks:** both changes hold.
- **The same task:** the later change wins, by the replicated Shelf's [clock](machine-tasks.md#1-the-replicated-shelf). Every machine works out the same answer, with nothing to ask you.
- **Done or queued wins over a pick,** whichever came later.
- **Over the limit:** all of them stay and the count says so. Nothing is thrown off, and the next pick is refused until the Desk is under 3.

| Apart: a pick on each Mac | Joined again: 4 of 3 |
|---|---|
| ![Each Mac's Desk has a different third task](one-desk-apart.png) | ![Both Macs show the same four tasks](one-desk-over.png) |

Linked machines hear of a change at once. Two picks in that instant can also make 4, with the same result.

**A machine you remove** takes its tasks off your Desk's list and count. It keeps them on its own.

## 6. The planner's Desk news

- **Every change reaches the planner, whichever machine it was made on,** once. The rule stays: it isn't told what it did itself.
- **A line names the task's machine** when that isn't the planner's own:

```text
[message from desk] task-7535 "Ink 2: drawing in the doc panes" (on jeremys-mac-studio) moved to the Desk
task-59ac "Fix the flaky diff subscribe test" merged into main and left the Desk
```

- **Each machine tells its own planner,** from its own copy of the Desk. A project with a planner on two machines has both told, and one planner's pick is news to the other. `On mbp:` news, passed on after a [planner move](planner-move.md#7-messages-schedules-news-and-the-phone), is no longer needed.
- **After time apart** the planner hears the outcome in one message: a task picked and shelved again meanwhile isn't mentioned.
- **The planner itself doesn't change:** it runs on one machine and moves with `kanna planner move`.

## 7. A project on only one machine

- **Its Desk opens on any of your machines.** The project is in Open Recent everywhere; its planner and tasks run on the machine that has the clone.
- **Machines without a clone** never run its tasks. You can pick, shelve and open tasks from them.
- **With its one machine away,** the Desk shows as last known, as in [5](#5-away-and-two-machines-edits).
- **A folder that isn't a git repo, or a repo with no commit and no origin yet,** can't be matched across machines, so its Desk is that machine's alone until it can.

## 8. How it's built

```mermaid
flowchart TB
    subgraph A["gus-macbook-pro"]
        AA["Kanna.app<br/>active task, windows"]
        AD["daemon<br/>task records, desk::view"]
    end
    subgraph B["jeremys-mac-studio"]
        BA["Kanna.app<br/>active task, windows"]
        BD["daemon<br/>task records, desk::view"]
    end
    AA -->|"pick, shelve"| AD
    BA -->|"pick, shelve"| BD
    AD <-->|"sync: the desk field"| BD
    AA <-->|"app link: panes of its tasks"| BD
    BA <-->|"app link: panes of its tasks"| AD
```

- **The record:** a task's replicated record gets `desk: {on, by}`, last writer wins, which any of your machines may write. It replaces `claim`, which named a machine and only the task's own machine wrote. `by` is who made the change, for the news.
- **One reader:** `desk::view(project)` gives the Desk and the Shelf from the records: `desk.on`, not done, not queued, the owner one of your machines, oldest birth first. The app, `kanna task list`, the phone, the limit and the news all use it. Live states come from each task's machine, or as last known when it's away.
- **The write is local:** pick and shelve go to the daemon of the machine you're on, which checks, writes and syncs. The task's machine acts on each change once, by its clock stamp: it sets the workspace's place, starts the task after a pick, and keeps Shelf runners off it.
- **A workspace's place** is `desk` or `shelf`, with no app's name. An app shows a task's own windows only while the task is active there, as today.
- **The phone** loses its *Which Desk?* sheet and lists one Desk.
- **Upgrade:** every task with a claim is `desk.on`, dated when it was claimed. Each machine reads the claims in its own copy that way, so a machine that is away keeps its tasks on the Desk, and any later change to one wins. Two full Desks join as 6 of 3, and nothing moves. The [protocol](machine-versions.md#2-protocols) goes up, so your machines must be updated together; one that isn't shows as Incompatible, with its tasks as last known.
- **Order:** the record, the reader and the CLI on two daemons first; then the app; then toasts and news; then the phone.

**What it costs:** claims run through the daemon, app, CLI and phone, and all four change. The alternative, an Other Desks section, is far smaller, but it keeps two limits and a pick that takes from the other Mac.

## 9. Tasks this replaces

| Task | With one Desk |
|---|---|
| Desk view: tasks on another machine's Desk are shown | **Unnecessary:** there is no other Desk. End it |
| Sort the Desk's rows by age across machines | **Unnecessary:** the reader sorts by the records' birth. End it |
| A refused pick leaves the task where it was (ready, on the Studio) | **The bug can't happen** once this is built. Worth merging now: it fixes today's Desks, and its two-daemon test carries over |
| `kanna task list` shows what is on another machine's Desk (ready, on the Studio) | **Half unnecessary:** "on NAME's Desk" goes. The real state of a task elsewhere is still needed, so merge it now and build on that |
| A task's messages reach the planner of the Desk that shows it | **Unnecessary:** a planner's messages already follow it ([planner move §7](planner-move.md#7-messages-schedules-news-and-the-phone)), and its news is [6](#6-the-planners-desk-news). Check its test cases against main, then end it |
| The Desk's size is a setting, 3 to 5 (built, not merged) | **Still wanted, but changes:** the size must be one value for all your machines, not one in each settings file |
| Adopting the phone's planner doesn't leave two Desks on one project | **Still needed:** that is two windows and two planners on one Mac |

The two Studio branches weren't read for this spec: their rows go by the tasks' descriptions.

## 10. Tests

- **`crates/kanna/tests/machines_desk.rs`,** two daemons: the same list and order on both; a pick on `a` of a task on `b` starts it on `b`; a refused pick changes no record, agent or state; edits while apart (different tasks, the same task, done against pick, over the limit); a pick and a shelve made while `b` is away; a removed machine; the upgrade from claims.
- **Unit:** `desk::view`, and the news from records, each change told once and never to the planner that made it.
- **e2e in `scripts/e2e/machines.sh`,** two instances with their apps: both Desk views alike, each with its own active task; the same task active on both; shelved on one while active on the other; a toast to the Mac used last.
- **By hand:** the MacBook Pro and the Studio, the lid closed and opened between changes.

## 11. Rejected

- **An Other Desks section** (branch `desk-view-other-desks`): see [what it costs](#8-how-its-built).
- **One machine keeps the Desk** and the others ask it: never over the limit, but with that machine asleep you couldn't change the Desk.
- **The Desk kept by Kanna Cloud:** paired machines need no account, and the Desk would stop working offline.
- **Dropping the newest task when a merge goes over the limit:** it would undo something you did on purpose.
- **A shared active task:** what you do on one Mac would change the window on the other.

[Each app's Desks](app-desk.md#5-rejected) once rejected a shared Desk because one app's pick would fill another's. That was before one person worked on two Macs; now it's the point.
