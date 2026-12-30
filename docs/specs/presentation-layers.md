# Presentation Layers

**Status:** approved, being built (diffs, terminal IDs, the daemon-owned layout saved in kanna.db, frames, dock widths and text size in the app, and content IDs in place of pane IDs are built) · **Changes:** [architecture](architecture.md#2-what-the-daemon-keeps-what-the-apps-keep), [layout](layout.md), [app link](app-link.md), [workspaces](workspaces.md) · **Related:** [tasks](tasks.md), [diff viewer](diff-viewer.md), [restarting the daemon](daemon-restart.md)

Kanna's daemon runs headless, and any number of apps (the Mac app now, others such as iOS later) connect to it to view tasks and their workspaces. So what a task *is* and how it's *presented* are split into three layers: the **work** and the **logical presentation** live in the daemon and work with no app; the **physical presentation** lives in each app. Today the layers are mixed, and that's caused real bugs: diff panes go blank after a daemon restart, a restarted task's terminal couldn't be typed into, and Done left ghost windows.

## Contents

1. [The three layers](#1-the-three-layers)
2. [Who changes what](#2-who-changes-what)
3. [IDs](#3-ids)
4. [Content](#4-content)
5. [Decisions](#5-decisions)
6. [kmux](#6-kmux)
7. [Glossary](#7-glossary)

## 1. The three layers

```mermaid
flowchart TB
    subgraph CLIP["CLI processes"]
        CLI["kanna CLI, agents"]
    end
    subgraph M["Mac app process"]
        PM["1 · Physical<br/>windows · Desk windows<br/>panes · sizes<br/>text size · focus"]
    end
    subgraph I["iOS app (later)"]
        PI["1 · Physical"]
    end
    subgraph D["daemon process (headless)"]
        L["2 · Logical<br/>workspaces · windows<br/>tabs · arrangement<br/>shown tab · focus<br/>zoom"]
        W["3 · Work<br/>tasks · agents<br/>runners · scripts<br/>terminals · diffs<br/>files · pages"]
        L -->|"by content ID"| W
    end
    subgraph OS["4 · OS"]
        PTY["ptys<br/>(through the keeper)"]
        GIT["git, files"]
    end
    CLI -->|"socket"| L
    PM -->|"socket"| L
    PI -->|"socket"| L
    W -->|"reads, writes"| PTY
    W -->|"watches, runs"| GIT
    classDef ours fill:#2f6f4f,stroke:#6fcf97,color:#ffffff
    classDef os fill:#4a4a55,stroke:#9a9aa8,color:#ffffff
    classDef client fill:#6b4f2f,stroke:#e0a960,color:#ffffff
    class PM,PI,L,W ours
    class PTY,GIT os
    class CLI client
```

Green: Kanna's code. Grey: the OS. Orange: clients. Clients and apps send the same commands on one socket: layout commands to the logical layer, content commands (`send`, `read`) straight to work. Apps also subscribe there, and the daemon publishes every change to them; it never asks an app for anything. The full stack, keeper included: [architecture](architecture.md#1-the-stack).

| Layer | Lives in | What's in it |
|---|---|---|
| **1 · Physical presentation** | each app | **Windows**: where each of a workspace's windows is, and how the app spreads tabs across windows; the app's own **Desk windows** (which task is active in each, and when each task was last active there); **panes** as views of content; sizes, **text size** (⌘+ and ⌘−, a page's or a terminal's scale), font, first responder, the dock's width. |
| **2 · Logical presentation** | daemon | Each task's **workspace**: its docked agent and its tabs, and any **extra windows** it asked for, each with tabs of its own; what each tab shows, by content ID; the arrangement as structure (this beside that, a ratio only as a hint); what the task is presenting: the shown tab, the focused content, and the **zoomed** content (`kanna zoom`: one content fills its tab); whether it's on the **Desk** or the Shelf, the same for every app; a **planner workspace** per Desk window for its planning terminal. |
| **3 · Work** | daemon | **Tasks** as units of work: worktree, branch, agent, turns, runners, scripts, history, and whether it's queued, running, stopped or done. **Content**, each with an ID of its own: terminals, diffs, files, pages ([4](#4-content)). |

- **The daemon publishes every change** to work and logical presentation. An app connects, subscribes, and renders; on every (re)connect it subscribes again and gets the current state, so nothing depends on what the daemon was told before it restarted.
- **Every logical command works with no app.** A task opens a tab, shows a diff, focuses its spec, all in the daemon; an app that opens later shows the workspace as the task left it.
- **Logical windows, physical windows.** A task may ask for an extra window (`open --window new`); that's logical, so every app shows it, and the app realizes it at a default position that the user can then move. Independently, an app may spread a workspace's tabs across more windows of its own (a tab torn off): that's physical, and the task neither sees nor cares.
- **Physical state never leaves the app.** Pane and window IDs, frames, sizes and focus are the app's; the daemon never stores them and the CLI never sees them. The one exception is which workspace each of the app's Desk windows shows, which the app tells the daemon (not saved) so the CLI can name a Desk's window ([Desk windows](desk-windows.md)).
- **An agent's commands are the same whichever machine's app shows its workspace:** [remote workspaces](remote-workspaces.md).
- **A project has [one Desk](one-desk.md),** shared by every app on every machine, as the Shelf is. Each app keeps its own windows onto it, and its own active task ([the app and the Desk](app-desk.md)): making a task active in one app doesn't change another.

## 2. Who changes what

| Change | Made by | How |
|---|---|---|
| Start, stop, done, a turn, a runner, a script | the daemon, on a command from the CLI, an agent or an app | work |
| Open a tab, close it, rename it, move it to another workspace, focus or zoom content, pick or shelve a task | any client: the CLI, an agent, or an app (a drag, ⌘W) | a logical command, the same one the CLI sends |
| Window frames and positions, tabs torn off into windows, splits' sizes, text size, which of the Desk's tasks is active, when each was last active, first responder | the app alone | local; saved by the app |
| Make a task active, show the Desk view | the user in an app, or `kanna task activate` and `park` | physical, in one app ([which one](remote-workspaces.md#2-which-app-answers)), started if none is running |
| Move a task to the Desk or back to the Shelf | the user in an app, or `kanna task pick` and `shelve` | work: the task's replicated record, for every app on every machine ([one Desk](one-desk.md)) |
| A terminal's grid size | the app that last resized it (as tmux's `latest`) | `resize`, a work command; with no app it keeps its size |

- **An app is a client like any other** for work and logical presentation: dragging a tab to another workspace sends the `move` the CLI would, and the app redraws when the change comes back.
- **Stop** hangs up the task's tab terminals (the daemon finds them in its workspace) and **Start** reruns them, with no app needed. **Done** closes the workspace and its content; every app drops its views of it.
- **Hints, not orders:** a split's ratio and a line to scroll to are kept as hints that each app applies as it can.
- **Within a workspace, moving a tab between windows is the app's;** moving one to another workspace is a logical command.

## 3. IDs

```mermaid
flowchart LR
    T["task-3f9a1c2e"] -->|"has"| WS["ws-3"]
    T -->|"agent"| A["term-41"]
    WS -->|"dock"| A
    WS -->|"tabs"| TB["tab-9 · tab-10"]
    WS -->|"windows"| LW["win-2: tab-12"]
    TB -->|"shows"| C["term-44 · diff-2 · file-7 · page-3"]
    P["d1 (a Desk)"] -.->|"shows"| WS
    classDef d fill:#2f6f4f,stroke:#6fcf97,color:#ffffff
    classDef a fill:#2f4f8f,stroke:#7fa7ff,color:#ffffff
    class T,WS,A,TB,LW,C d
    class P a
```

| ID | Of | Made by | Seen by |
|---|---|---|---|
| `task-3f9a1c2e` | a task | daemon ([task IDs](task-ids.md)) | everyone |
| `ws-3` | a workspace | daemon | everyone |
| `win-2` | a logical window: one of a workspace's, or free; each app gives it a frame | daemon | everyone |
| `tab-9` | a tab in a workspace | daemon | everyone |
| `term-41`, `diff-2`, `file-7`, `page-3`, `ios-1` | content | daemon; never reused | everyone |
| `pty-52` | the program running behind a terminal pane, one per start ([durable panes](durable-panes.md)) | daemon; never reused | the keeper, the daemon, the app link |
| `d1` | one of an app's Desk windows | each app | that app, and the CLI (as a window: [Desk windows](desk-windows.md)) |

- **A restart keeps the pane's ID.** `restart term-41` (or a task starting again) runs a new `pty-N` behind `term-41`, which the pane's record names, and an app sees that change and makes a new surface instead of reusing the exited one ([durable panes](durable-panes.md)).
- **A task keys on its agent's pane ID and its workspace ID,** both in its record, and neither changes when the task starts again.
- **Upgrading:** the first daemon with content IDs renames the old `pN` once, at start: a terminal's pane takes its terminal's ID (`term-N`), and other content takes the next ID of its kind (`file-1`, `page-1`, …), in the terminal records, the saved layout and the tasks' `terminal` column alike.
- **`KANNA_TERMINAL`** replaces `KANNA_PANE` in a terminal's environment: the pane ID of the caller a command acts for. `kanna` finds the caller's task and workspace from it.
- **Content commands take content IDs:** `send`, `read`, `send-key` and `restart` take a terminal ID (or its name); pane IDs are no longer accepted. **Layout commands** (`open`, `close`, `focus`, `rename-tab`, `move`, `move-tab`) act on logical presentation and take workspace, tab and content IDs.

## 4. Content

| Kind | Identity | Shared | Ends |
|---|---|---|---|
| Terminal | a pane's ID, with a `pty-N` behind it; `restart` starts a new pty | by every tab and app that shows it | closed, or its task done |
| Diff | folder + git args: opening the same diff again gives the same ID | one watcher for all subscribers | when the last subscriber leaves (no grace period) |
| File | path + kind (`md`, `code`) | as the diff | closed from its last tab |
| Page | one browsing session: URL, title, history | by the tabs that show it | closed |
| iOS | a simulator device and app; only a Mac app can show it | — | closed |

- **Diffs:** an app subscribes to `diff-2` and gets the diff and every change; the daemon runs one watcher per folder + git args and stops it when the last subscriber leaves. An app subscribes again on every (re)connect, so a restarted daemon starts the watcher again. A failed diff answers an error that the pane shows, never a blank page.
- **Content in a workspace** appears once per workspace: opening content the workspace already shows shows its tab and focuses it.

## 5. Decisions

1. **The daemon runs headless** and publishes every change to work and logical presentation; apps subscribe and render.
2. **Three layers** as in [1](#1-the-three-layers); an app changes work and logical presentation only through commands, like any client.
3. **One Desk and one Shelf per project,** kept by the daemons; each app has its own Desk windows and active task ([the app and the Desk](app-desk.md)).
4. **Terminals:** a restart runs a new pty behind the same pane ID; `KANNA_TERMINAL` replaces `KANNA_PANE`.
5. **Diffs:** one watcher per folder + git args, shared, stopped when the last subscriber leaves.
6. **CLI:** content commands take content IDs, layout commands act on logical presentation with no app and take its IDs (`ws-3`, `win-2`, `tab-9`); the only app ID the CLI sees is a Desk's (`d1`), in replies about it and as a window it can name.
7. **Stop and Start** hang up and rerun a task's tab terminals from its workspace; **Done** closes it.
8. **Ruled out:** the app as the only owner of layout (a task could then open tabs only by starting the app); the daemon storing workspaces as an opaque app blob (something still has to understand a layout to change it); a grace period for diff watchers.
9. **`kanna task activate` and `park`** act on one app, starting it if none runs.
10. **kmux gets the same layers** ([6](#6-kmux)).
11. **A workspace has logical windows** (`win-N`, asked for by a task, realized by each app at a default position, then moved freely); an app may also spread tabs across windows of its own without the task knowing.
12. **Logical state is saved in `kanna.db`** with the tasks, so Done closes a task and its workspace in one transaction.

## 6. kmux

kmux has the same split, through [the kmux subtree](kmux-subtree.md) as a kmux PR (its note: `references/kmux/docs/presentation-layers.md`). Its core keeps the content and the logical presentation, with content IDs (`term-N`, `page-N`, `file-N`, `ios-N`), `tab-N`, `win-N` and `ws-N` in its protocol, CLI and state file (version 2). Its app keeps window frames and markdown magnification in a file of its own, and changes the core only by requests: a dropped divider is `resize {tab, path, index, share}`, as in Kanna. kmux stays the reference model ([kmux is the reference](kmux-reference.md)), and Kanna passes its new cases.

Where kmux differs, for kmux's sake:

- **One process.** kmux's core runs in its app, and publishes to it in-process (`onChange`): Ghostty's terminals live in the app, so there is no server to split off yet, and no socket `subscribe`.
- **No diffs.** kmux has no diff panes; `diff-N` stays Kanna's.
- **Markdown magnification is the app's.** Kanna's mux state no longer saves a pane's `zoom` either.

## 7. Glossary

| Term | Meaning |
|---|---|
| **Content** | Something a tab shows that has an ID of its own in the daemon: a terminal, a diff, a file, a page, an iOS device. |
| **Zoomed** | Logical: one content fills its tab (`kanna zoom`), as the task presents it; every app shows it so. |
| **Text size** | Physical: how large one app draws a page or a terminal (⌘+, ⌘−); local to that app. |
| **Pane** | One app's view of content; local to that app. |
| **Planner workspace** | A Desk's workspace with no task: its planning terminal. |
| **Subscribe** | An app asks the daemon for something's current state and every later change. |
