# Remote Workspaces

**Status:** built (2026-11-08); a task's requests go to the app used last since [one Desk](one-desk.md#4-opening-a-task-that-runs-elsewhere) · **Builds on:** [one Desk](one-desk.md), [presentation layers](presentation-layers.md), [one link per machine](machine-links.md), [files and threads](files-and-threads.md), [port tunnels](port-tunnels.md) · **Tested:** e2e `remote_workspace`, `one_desk_toast`, `cargo test -p kanna --test machine`

An agent's calls to `kanna` are the same whether the app showing its task runs on its own machine or on another. The agent acts only on its own workspace, which its daemon keeps (the logical layer); any app of yours, on this machine or another, can draw it. The agent never knows or names where the user is looking: there is no `--app` or machine argument for it.

## Contents

1. [The rule](#1-the-rule)
2. [Which app answers](#2-which-app-answers)
3. [File pages, from any machine](#3-file-pages-from-any-machine)
4. [The audit](#4-the-audit)
5. [Tests](#5-tests)
6. [Not in this change](#6-not-in-this-change)

## 1. The rule

```mermaid
flowchart LR
    subgraph studio["jeremys-mac-studio"]
        agent["task-894b's agent<br/>kanna screenshot · open · toast"]
        daemon["daemon<br/>ws-3: on the Desk"]
        own["studio's own Kanna.app<br/>(not showing ws-3)"]
        files[("worktree<br/>page.html, style.css, logo.png")]
        dev["dev server<br/>127.0.0.1:5173"]
        agent -->|"socket"| daemon
        daemon --> files
        daemon -. "what no workspace holds,<br/>or when it was used last" .-> own
    end
    subgraph mbp["gus-macbook-pro"]
        app["Kanna.app<br/>draws ws-3"]
    end
    daemon <-->|"app link over iroh<br/>screenshot · app.front · toast<br/>file.read · file.subscribe · port stream"| app
    dev -. "port tunnel" .- app
    classDef ours fill:#2f6f4f,stroke:#6fcf97,color:#ffffff
    classDef client fill:#6b4f2f,stroke:#e0a960,color:#ffffff
    classDef os fill:#4a4a55,stroke:#9a9aa8,color:#ffffff
    class daemon,own,app ours
    class agent client
    class files,dev os
```

- **The agent talks to its own daemon only**, on `$KANNA_SOCKET`, with the same commands and replies on any machine.
- **The daemon knows who shows the workspace:** each attached app says which workspaces it shows. A planner's, a quiz's or a merge queue pane's place names its app (`{planner: mbp}`), by the `client` of its hello ([links §4](machine-links.md#4-projects-and-the-desk)).
- **Everything the app draws comes over the link:** terminals, files, diffs, logs, threads, a page's files, and a dev server on the agent's loopback through a port tunnel. The app reads nothing of a pane's from its own disk or network for another machine's task.
- **No view, said plainly.** A command that needs a view, with no app showing the workspace, fails as it does locally: `not_shown` when the workspace is on the Shelf or its tab isn't showing, `no_app` when no app is attached.

## 2. Which app answers

A request for "the app" (`screenshot`, `app.front` after a `focus`, a `toast`, `app.snap`) goes to one app, chosen by the workspace it's about. The daemon finds that from the request's `workspace`, its `window`, or its pane (`pane`, `from`, `task`).

1. **A task's workspace, on the Desk or the Shelf: the app you used last,** first among the attached apps showing it, else among all that are attached. With none used yet, this machine's own app.
2. **A planner's, a quiz's or a merge queue pane's workspace: the app that has it,** named by its place (`{planner: mbp}`). `mac`, this machine's own app's client, matches only the app on the local socket, so a remote app can't pass for it by naming itself `mac`. With that app closed, the target app.
3. **No workspace** (`kanna PATH`, a free window, a toast from outside any terminal), **and `task activate` and `task park`,** which change what the machine you run them on shows ([one Desk §3](one-desk.md#3-pick-shelve-and-the-limit)): **the target app** ([app link §3](app-link.md#3-rules)): this machine's own app; on a machine that has never had one, the remote app last used.
4. **No app attached:** `screenshot` is `no_app`, and a toast is held for up to a minute for the next app to attach.

**Used** means typed, scrolled, or brought Kanna to the front. Each app tells every daemon it's linked to which of that machine's workspaces it shows (`showing`) and when it was last used (`active`), and typing or scrolling in one of a daemon's terminals counts there too. The daemon keeps both for the connection only, so a closed app is never chosen.

```mermaid
sequenceDiagram
    participant A as agent on studio
    participant D as studio's daemon
    participant S as studio's own app
    participant M as Kanna.app on mbp
    M->>D: showing {workspaces: [ws-3]} · active {ago: 0}
    A->>D: screenshot {pane: page, from: term-12, dir: $TMPDIR}
    Note over D: page is in ws-3, on the Desk:<br/>mbp's app shows it and was used last
    D->>M: screenshot {pane: page} (the app's iroh link)
    M-->>D: {png, window, pane, width, height}
    Note over D: writes the PNG on studio
    D-->>A: {path: /var/…/kanna-page-…png}
    A->>D: toast "Build finished" {from: term-12}
    D->>M: toast (about ws-3's pane)
    Note over S: gets neither
```

- **The request goes to the app itself**, on the iroh link it holds to studio's daemon ([links §1](machine-links.md)); mbp's own daemon is not in the path.

- **`kanna toast` sends its caller** (`from`, as other commands do), so a toast from an agent goes by its workspace. A toast about a `--pane` or `--task` goes by that pane's workspace.
- **`kanna capabilities`** says `Kanna.app: attached` when any app is attached to the daemon, this machine's or another's.
- **Why the app used last:** a task on the [one Desk](one-desk.md) is on no app's Desk in particular, and several apps can show it. The one you used last is where you are.

### Screenshots render where an app is (planned)

The app showing the workspace draws a pane that isn't on screen (another tab, a Desk task that isn't active, a running Shelf task) off screen, as [screenshot](screenshot.md#1-rules) says, so a parked remote task's pane is shot with `"hidden": true`. An unattended task on a Linux VM, with no app attached, can't get one. Planned on top of it: a screenshot is a render of the pane, not a capture of a screen, made by an app chosen from where the request comes from:

```mermaid
flowchart TD
    R["screenshot PANE<br/>at the requester's daemon"] --> Q{"this machine has<br/>its own app attached?"}
    Q -- yes --> L["its own app renders the pane<br/>(a Mac asking about a VM's pane<br/>draws it from the link)"]
    Q -- "no (a Linux VM)" --> P{"a peer's app<br/>attached?"}
    P -- yes --> M["that app renders it:<br/>the one §2 picks"]
    P -- no --> N["no_app"]
    L --> O["on screen: cut from the window<br/>not on screen: drawn in an off-screen window"]
    M --> O
    O --> W["PNG written on the requester's machine"]
```

- **The requester's own app first.** A Mac renders its own agents' panes, and a VM's panes when it asks about them (once [another machine's task by ID](#6-not-in-this-change) lands), from what the link already carries: no PNG crosses the network.
- **Else a Mac peer's app.** A Linux VM has no app, so its daemon sends the request to an attached app (§2). From the VM's side that app is just "the app": the agent's command is the same.
- **Off screen, never shown.** A pane that isn't on screen is drawn in an off-screen window of its own at its last size, then dropped. The Desk, the shown tab and focus never change, as now.
- **No renderer on Linux.** With no app attached anywhere, `no_app`, as a Mac with its app closed.
- **Built by** "Screenshots of hidden panes" (the off-screen drawing) and, after it, the choice of app above in the daemon's routing (`app_link.rs`).

## 3. File pages, from any machine

`kanna open web page.html` (or a `file:` URL) from a task on another machine used to be refused ("a page from studio opens only over http or https"), so an agent served the folder itself and opened `http://172.16.0.102:8765/…` on the LAN. Now the page comes through the daemon as markdown and code do, and so does a page from this Mac's own disk: every machine's file pages take the same path, and the app reads none of them from its own disk.

```mermaid
sequenceDiagram
    participant W as WebKit (web pane)
    participant H as MachineFiles (scheme handler)
    participant D as daemon on studio
    Note over W: page-3@studio has url file:///w/site/index.html
    W->>H: kanna-file://files/w/site/index.html
    H->>D: file.read {view: page-3, path: /w/site/index.html, data: true}
    D-->>H: {path, type: file, data}
    H-->>W: 200, text/html
    W->>H: kanna-file://files/w/site/style.css (relative to the page)
    H->>D: file.read {…/style.css, data: true}
    D-->>H: {data}
    H-->>W: 200, text/css
```

- **A scheme of the app's own,** `kanna-file://files/PATH`, served by a `WKURLSchemeHandler` (`MachineFiles`) with `file.read` on the pane's link (this Mac's own daemon for a local task). Relative images, stylesheets, scripts and fetches resolve against it, so they come from the same machine's folder.
- **The URL both ways.** The daemon, `kanna` and the agent only ever see `file:///PATH`; the app maps it to the scheme to load and back when the page navigates (`MachineFileURL`).
- **Only the page's folder.** Each pane's handler serves files under the folder of the page it opened, checked on the path's text (`.` and `..` resolved without touching this Mac's disk, components compared byte for byte) and on the real path the daemon reports, against the page's real folder learned from the page's own load (nothing else loads before it), so a symlink can't lead out; anything else fails to load. A page could otherwise read any file of its machine through `file.read` (`~/.ssh`) and send it anywhere, as a `file:` page couldn't: WebKit kept it from reading other files. A page that uses files above its folder (`../shared.css`) is opened from that higher folder instead.
- **A data store per machine,** the one its tunnelled pages use, so another machine's file pages share no storage with this Mac's. This Mac's file pages keep the default store.
- **The origin is `kanna-file://files`,** one for all of a machine's file pages, as `file://` was. A page on this Mac lost what it had kept in `localStorage`, IndexedDB or cookies under `file://` once, when it moved (2026-11-08, decided with the user). Page comments didn't move: their threads are kept under the file's path, and a comment's place on the page is its `#hash`, selector and box (`PageMarkupView.page(for:)` takes the path from the scheme URL).
- **Types** from the file's extension (`text/html`, `text/css`, `text/javascript`, images, `application/wasm`, …); `Cache-Control: no-store`, so a reload reads the file again.
- **A dev server is not a file page.** `vite` (or any server on the machine's loopback) opens as `http://localhost:5173`, through the [port tunnel](port-tunnels.md), HMR included. A built app opens from its `dist/index.html` here only when its asset paths are relative (Vite's `base: './'`): the default `base: '/'` writes `/assets/…`, which is above the page's folder and refused, as it failed from a `file:` URL.
- **Limits** are `file.read`'s: a file over 8 MiB, a folder or a network path fails that load.

## 4. The audit

Every command an agent uses on its workspace, run from a task on another machine whose workspace this Mac's app shows, with that machine's own app also running (the case that leaked: task-894b on jeremys-mac-studio, shown on gus-macbook-pro).

| Command | Works with a remote app? | What differs |
|---|---|---|
| `open` (terminal), `send`, `send-key`, `read`, `restart` | yes | nothing: terminals live in the daemon and keeper, and the app attaches over its link |
| `open md`, `open code`, `navigate` to a doc | yes | nothing: `file.subscribe` and `file.read` on the link ([files and threads](files-and-threads.md)) |
| `open diff`, `open log` | yes | nothing: `diff.subscribe`, `log.subscribe` on the link |
| `open md --diff` | yes | nothing: the daemon sends the base |
| `open web FILE.html`, `open web file:///…` | **fixed** | was refused unless served over http; now loaded through the daemon with its relative files (§3) |
| `open web http://localhost:PORT` | yes | nothing: a [port tunnel](port-tunnels.md) carries it; the daemon keeps `localhost:PORT`, the agent never needs a LAN address (e2e `machine_remote_web`) |
| `open web https://…` (a public page) | yes | loaded by the app over its own network, as any page is |
| `open serial` | yes | nothing: the daemon reads the port on the agent's machine |
| `open ios` | **no** | refused: the simulator runs in the app, on its Mac. Running it for a task on another machine is the Shelf task "Cloud 12: Build jobs and iOS from remote tasks" (§6) |
| `comment`, `tour` | **fixed** | `app.snap` needed this machine's own app, `no_app` without it; now any attached app snaps (§2) |
| `markup` (a doc), `markup reply` | yes | nothing: threads are kept by the daemon |
| `markup` (an HTML page) | **fixed** | had no page to mark up; the pane now takes comments on another machine's page and sends them to the agent, its threads kept by the daemon as a doc's are |
| `screenshot` | **fixed** | asked only this machine's own app, which doesn't show the workspace (`not_shown`, or `no_app` with it closed); now the app showing the workspace, and the PNG is written on the agent's machine; a pane not on screen is drawn off screen by that app ([screenshot](screenshot.md#1-rules)); the requester's own app first is [planned](#screenshots-render-where-an-app-is-planned) |
| `focus` | **fixed** | the window was brought forward by this machine's own app; now by the app §2 picks |
| `zoom`, `close`, `rename-tab`, `move`, `move-tab`, `resize`, `arrange` | yes | nothing: logical, in the daemon |
| `workspace list` | yes | nothing: the daemon's view |
| `toast` | **fixed** | showed on this machine's own screen; now where you are (§2) |
| `capabilities` | **fixed** | said not attached while only another machine's app was; now any attached app counts |
| `task activate`, `task park` | **as designed** | act on this machine's own app, whichever machine runs the task and whichever app shows it (only when the user asks): they change what this Mac shows |
| `task ready`, `task send`, `task messages`, `task subscribe`, `task events`, `task list`, `task new`, `status`, `schedule …` | yes | nothing: work, in the daemon |
| `task pick`, `task shelve` | yes | nothing: the Desk is the project's, on every machine ([one Desk §3](one-desk.md#3-pick-shelve-and-the-limit)) |
| `diagrams check`, `pipeline check` | yes | nothing: the CLI alone |
| `phone …` | yes | nothing: the phone has [a stream of its own](mobile-link.md#3-the-phone-stream) |

**Tabs opened before the pick** (fixed 2026-12-27). An app drops the views of a task's panes it shows nowhere. Opened later on another machine, the task's tabs came with the layout but nothing started what's in them: the tab was there and its pane blank, with no error, until the app attached again. The app now starts a pane from the daemon's record whenever it gets a place for it ([app panes §3](app-panes.md#3-rules)), whatever its type. The pane then subscribes as any other, so changes are pushed and an idle one sends nothing.

## 5. Tests

- **`cargo test -p kanna --test machine`**: vm with its own app and a remote app `mbp` attached; a task's screenshot, toast and focus go to the app used last among those showing it, else among all; a workspace placed `{planner: mbp}` reaches `mbp`; a pane in a free window reaches vm's own app; with vm's own app gone the screenshot still reaches `mbp`, and `debug.app` is still `no_app`.
- **e2e `remote_workspace`**: this Mac's daemon and a second private instance, vm, paired over iroh loopback, vm with its own app attached beside this Mac's. One task on each, both on the Desk. The same command set runs from each task's agent (`open md`, `open code`, `open diff`, `open web` of an HTML file with a stylesheet, an image and a script, refused a file outside its folder, `markup` on the doc and on the page, `comment`, `focus`, `zoom`, `screenshot` with and without `--force` over a file, `toast`, `read`, `close`, `workspace list`) and the two transcripts must be the same as each other and as the one written in the scenario; vm's own app gets no toast; with vm's app gone the screenshot still works; parked, the pane is drawn off screen (`"hidden": true`).
- **e2e `machine_picked_docs`**: tasks of vm's, vm's app attached, with a doc, code, diff and page open, opened on this Mac from the Desk and by way of the Shelf: every tab shows, the doc with its image, the agent's edit, a comment and its reply; idle, the link carries almost nothing.
- **`KannaLinksTests` `MachineFileURLTests`**: the mapping both ways, relative files, only the page's folder, other URLs left alone, the types.
- **`KannaDocsTests` `PageForTests`**: a page is marked by its path from the scheme URL, never a `file:` URL or a file that isn't HTML.
- `machine_two_apps`, `machine_remote_task`, `machine_remote_files`, `machine_remote_web`, `screenshot`, `web_md_ios_panes`, `code_tour`, `cli_caller`, `path_last_in_front` and `file_panes` pass unchanged; `toasts`, `page_comments` and `md_comments` fail at the same step with and without this change (2026-11-08, main at c58fcde0).
- With this Mac's file pages on `kanna-file:` too, `web_md_ios_panes` and `remote_workspace` pass; `page_comments` fails at `box_fits` as it does on main (2026-11-08, main at 65bc5b8b).

## 6. Not in this change

- **iOS panes for a task on another machine:** the Shelf task "Cloud 12: Build jobs and iOS from remote tasks".
- **Screenshots of panes not on screen:** [planned in §2](#screenshots-render-where-an-app-is-planned).
- **Reaching another machine's task by ID** from the user or planner (task-6ac8), and machine-qualified pane IDs on the CLI (`term-21@studio`).
