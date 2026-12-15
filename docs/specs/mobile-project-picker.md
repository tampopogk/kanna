# Phone: the Project Picker

**Status:** built · **Tested:** `FlowTests` `testACrowdedPickerShowsRecentThenAll`, `testEightProjectsShowFourRecentAndAll` and `testAFewProjectsAreAllInTheSheet` on the fixture backend (`-projects N`, up to 20), on an iPhone SE (3rd generation) simulator; `machines_shelf` `a_phone_hears_which_machine_has_tasks_working_in_each_project` (two daemons) · **Part of:** [Kanna on the phone](mobile-app.md) · **Mockup:** [`references/mockups/mobile-project-picker.html`](../../references/mockups/mobile-project-picker.html) · **Builds on:** [Machines and Stats §3](mobile-machines.md#3-the-link-moves), [Shelf §1](mobile-shelf.md#1-the-list-and-a-task)

Tapping the project's name at the top of any tab opens the picker. It shows the current project and the three opened last on this phone, then **All projects**: every project, A to Z, with a search field. Each row says where its planner or its tasks need you or are working, so you can tell from the picker which project to open.

![Recent with 20 and 8 projects, three projects, All projects, a search, a long name at the top](mobile-project-picker.png)

## Contents

1. [Why](#1-why)
2. [Recent](#2-recent)
3. [All projects](#3-all-projects)
4. [A row](#4-a-row)
5. [What's busy where](#5-whats-busy-where)
6. [References](#6-references)
7. [Rejected](#7-rejected)

## 1. Why

The first sheet was a fixed-height stack with no scrolling. With eight projects on an iPhone SE, the stack overflows the sheet: its heading and the current project are pushed off the top. With 20, most rows can't be reached, and neither can *Pair with another machine*. Two clones with one folder name look the same, and a long name is cut off.

| 8 projects | 20 projects |
|---|---|
| ![The old sheet with 8 projects](mobile-project-picker-before-8.png) | ![The old sheet with 20 projects](mobile-project-picker-before-20.png) |

## 2. Recent

- **Recent means opened on this phone.** The phone keeps the last 20 projects you opened, newest first, by project identity (`recentRepos` in its defaults), so a project stays recent when its planner moves to another machine. Projects no machine lists any more drop out.
- **Four rows:** the current one first, with a check, then the three opened before it. Before you've opened four, the rest are filled from the other projects: those that need you first, then those working, then in `hello`'s order.
- **Five projects or fewer** show all of them, headed *Projects*, with no All row.
- **The All row** says how many projects there are, and names any project outside Recent that needs you.
- **The sheet fits its rows,** at most five and *Pair with another machine*, and closes when you pick. It covers the tabs and the message box only while it's open.

## 3. All projects

- **Pushed inside the sheet,** which grows to full height; *‹ Recent* goes back.
- **A to Z** by name, then by planner machine. The current project keeps its check.
- **Search** sits at the top and is always there, unfocused until tapped. It keeps the projects whose name, or planner machine, contains what you type, ignoring case, and marks the match. Return opens the first match. No match says so.

## 4. A row

- **Title:** the project's name, one line, truncated at the end. Two projects with the same name (two clones that aren't one repo) each add their planner machine: *kanna · studio*.
- **Dot:** the planner's status, as before; dashed when its machine can't be reached.
- **The line under it,** first match wins:
  1. Offline: *Offline · mbp last seen 8:12*.
  2. What needs you, then what's working: *Planner asks you · 1 needs you on mbp · 2 working on studio*. Needs you is in the warning colour.
  3. The planner's last line, or *On studio* when there's none.
- **The name at the top** of every tab truncates before its chevron and the chip, so a long name never pushes them off.

## 5. What's busy where

Live task status isn't in the replicated Shelf ([Shelf §1](mobile-shelf.md#1-the-list-and-a-task)), so the counts are asked for when the picker opens, as `tasks.list` does for one project.

```mermaid
sequenceDiagram
    participant P as phone
    participant H as linked machine
    participant O as each other machine
    P->>H: projects.busy
    H->>H: here.busy over its own tasks
    H->>O: machine call here.busy
    O-->>H: {projects: {IDENTITY: {working, needs}}}
    H-->>P: {projects: [{repo, machine, working, needs}]}
```

- **`here.busy`** counts this machine's tasks by project identity: `working`, and `needs` (a pane that needs you, a task stopped needing you, or one that asked the phone). Projects with neither are left out.
- **`projects.busy`** merges its own answer and each machine's that answers within the peer wait; one that's away or doesn't know the request is left out, so the rows show what's known.
- **The phone** keeps the last answer while the app runs and draws rows from it at once; each opening of the picker asks again, and the reply replaces it.

## 6. References

- **GitHub mobile:** Home shows recent repositories, then *Repositories* opens the full list with a search field.
- **Slack:** the workspace switcher shows each workspace's unread mentions beside it, which is what *needs you* is here.
- **Xcode's *Open Recent*** and the macOS *Recent Items*: recent by what you opened, not by what changed.

## 7. Rejected

- **Recent by activity on the machines:** rows would move while you aim for them, and what changed lately is already on the row's line.
- **Grouping by machine:** a project is one repo across machines ([Machines and Stats §1](mobile-machines.md#1-the-project-record)), and most rows would sit under the same machine.
- **Letter heads in All projects:** at 20 projects most letters head a single row, which costs a row's height each on a small screen.
- **Replicating each task's live status** so `hello` could carry the counts: every status change would be a write to a log that's never compacted.
