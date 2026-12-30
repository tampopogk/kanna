# The App Link

**Status:** built · **Builds on:** [architecture](architecture.md) · **Related:** [the daemon follows the app's build](daemon-build.md), [layout](layout.md), [app panes](app-panes.md)

The app is a client of the daemon, like the CLI, but it stays connected: it shows the daemon's terminals, types into them, draws the layout the daemon publishes, and answers the requests only the app can (its web, markdown and iOS panes, `debug.*`). The **app link** is that one connection, on the daemon's own socket (`$KANNA_SOCKET`). A link to a daemon on another machine carries the same lines over iroh, checked by protocol instead of build ([your machines](machines.md#5-the-app-link-over-the-network)).

## Contents

1. [The wire](#1-the-wire)
2. [Messages](#2-messages)
3. [Rules](#3-rules)
4. [The app starts the daemon](#4-the-app-starts-the-daemon)
5. [Glossary](#5-glossary)

## 1. The wire

**The control protocol's wire.** One JSON object per line, both ways. A message with `cmd` is a request, `{"id", "cmd", "args"}`; with an `id` it wants a reply, `{"id", "ok": true, …}` or `{"id", "ok": false, "error": {"code", "message"}}`, and without one it's a notice that gets none. Each side numbers its own requests, and a reply goes to the side that asked. Terminal bytes are base64 in a `data` field.

**Saying it's the app.** The app's first line is `{"id": 0, "cmd": "app.hello", "args": {"pid", "build", "keepsSocket": true}}`. The daemon answers `{"id": 0, "ok": true, "listener": true, "daemon": {"pid", "build"}, "panes": [{"id", "name", "type"}, …], "layout": {…}}`, listing every pane and the layout as it is, with a copy of its listening socket on the line (`SCM_RIGHTS`) when the app keeps it ([daemon socket](daemon-socket.md)), and the connection is an app link from then on. A daemon takes any number of apps at once: this machine's own app and any number on other machines ([links §2](machine-links.md#2-the-hello)), each with its own link. Only a second app of this machine gets `app_attached` and is closed: it would share the first's state folder and socket. If the daemon goes away, the app starts the next one on the socket it keeps, and on reconnecting says hello and attaches its terminals again.

**Several apps.** Every attached app gets the layout, panes, snapshots and notices. Each attaches the terminals it shows, gets their output on its own (§3) and has its own Desk windows ([the app and the Desk](app-desk.md)); the [Desk](one-desk.md) and the Shelf are shared. A request for "the app" goes to one of them (§3).

**The daemon follows the app's build.** `build` is the SHA-256 of the daemon binary. With no app of this machine attached, a hello of another build gets `other_build` and the daemon stops as on SIGTERM; the app then starts its own, which adopts every terminal. A hello without `build` is accepted. Detail: [daemon build](daemon-build.md).

```mermaid
sequenceDiagram
    participant A as Kanna app
    participant D as Kanna daemon
    participant C as kanna CLI
    A->>D: app.hello
    D->>A: ok, panes term-1 term-2, the layout
    Note over A: draw the layout's windows
    A->>D: attach pty-1
    D->>A: snapshot pty-1 (the screen, GHOSTSNP)
    D->>A: grid pty-1 80×24
    A->>D: resize pty-1 to fit the view
    D->>A: grid pty-1 (the size it now has)
    Note over A,D: from now on, both ways
    A->>D: input pty-1 (keystrokes)
    D->>A: output pty-1 (what the program wrote)
    C->>D: open --split right
    D->>C: ok, term-3 in win-1
    D->>A: layout (win-1 now splits term-1 | term-3)
    C->>D: debug.type pane s1
    D->>A: debug.type term-1 (names resolved to IDs)
    A->>D: ok
    D->>C: ok
```

## 2. Messages

| Message | From | What it says |
|---|---|---|
| `app.hello {pid, build, protocol, commit, client, relaunch, keepsSocket}` | app | I'm the app, of this build (and, on this Mac, I keep the socket); the reply accepts or refuses it (`app_attached` for a second app of this machine, `other_build`, `other_protocol`) and has the protocol, the daemon's machine and capabilities, its panes and layout, and the listener when this Mac's app keeps the socket and is accepted or refused for another build ([daemon socket](daemon-socket.md)); over the network `build` and `relaunch` are left out ([links §2](machine-links.md#2-the-hello)); `relaunch {path, args, env}` is how to start this app again after a crash ([crashes](crashes.md#3-detect-and-relaunch)) |
| `app.goodbye` | app | I'm quitting on purpose; sent and written before the link closes, so an app gone without it crashed or was killed ([crashes](crashes.md#3-detect-and-relaunch)) |
| `layout {windows, …}` | daemon | the layout changed; this is the whole view to draw ([layout](layout.md)) |
| `attach {terminal}` / `detach {terminal}` | app | I show (or no longer show) this terminal, by its pty ID (`pty-52`, [presentation layers](presentation-layers.md#3-ids)) |
| `snapshot {terminal, data}` | daemon | the terminal's whole screen as a GHOSTSNP snapshot; sent on attach, before anything else for that terminal |
| `grid {terminal, cols, rows}` | daemon | the terminal's size, after a snapshot or a resize |
| `output {terminal, data}` | daemon | bytes the program wrote since the snapshot, at most 64 KiB, and the terminal's next waits for the app's `taken` ([input latency](input-latency.md)) |
| `exited {terminal, code}` | daemon | the program ended |
| `status {pane, status}` | daemon | an agent pane's status changed (`working`, `needs-you`, `idle`), a terminal ended (`exited`), or `null` when it's no longer an agent; for every terminal, shown or not, and once per pane after `app.hello` ([agent status](agent-status.md)) |
| `input {terminal, data}` | app | bytes the view wrote: keys, paste, mouse and focus reports; written to the pty by the link's reader thread, not the daemon's main loop |
| `taken {terminal}` | app | the view's surface took the last `output` for this terminal, so the daemon may send the next |
| `resize {terminal, cols, rows, width, height}` | app | the view now fits this many cells (and pixels) |
| `used {terminal}` | app | the user scrolled this terminal's view, at the start of a gesture; `input` says the same of typing, so this app now sets its size ([pane sizes §3](pane-sizes.md#3-several-apps)) |
| `showing {workspaces}` | app | which of this daemon's workspaces its windows show, whenever that changes ([remote workspaces §2](remote-workspaces.md#2-which-app-answers)) |
| `active {ago}` | app | the app was used `ago` seconds ago: a key, a scroll or coming to the front; at most one a second |
| `settings {foreground, background, cursor, palette, scheme, cursorStyle, cursorBlink, graphemes}` | app | the terminal settings from the app's Ghostty config, sent before any attach and again when the config or appearance changes ([terminal](terminal.md#2-the-config)); the daemon takes them from the target app only |
| `app.front {window, workspace, pane?, tab?}` (with an `id`) | daemon | bring this focused pane's window forward, after a `focus`: the Desk showing the workspace, else the window; the reply's `front` is the window brought forward, or null ([physical layout §2](physical-layout.md#2-bringing-a-window-forward)) |
| `debug.*` (with an `id`) | daemon | a request from a client, passed on; the app's reply is the client's |
| `start`, `stop`, `pane`; `update`; the app's own requests | both | web, markdown and iOS panes ([app panes](app-panes.md)); `pane` also tells the app a terminal pane's new `terminal` when it starts again, and the app makes a new view for it |
| `diff.subscribe {view, path, args}` (with an `id`), `diff.show {view, show}`, `diff.unsubscribe {view}` | app | this view shows the diff of that folder and git arguments; the reply has its content ID and latest diff ([diff viewer](diff-viewer.md#5-how-its-built)) |
| `file.subscribe {view, path, kind}` (with an `id`), `file.unsubscribe {view}` | app | this view shows that file as `md` or `code`; the reply has its content ID and latest read ([file panes](file-panes.md#2-messages)) |
| `diff {content, serial, diff, updating}` | daemon | a subscribed diff changed |
| `quit` | daemon | the daemon is shutting down on purpose: quit, and don't start a daemon ([stopping an instance](instance-stop.md)) |
| `toast {id, title, detail, pane, task, about, sticky?, record?}` | daemon | show a toast; also each one held while no app was attached, after `app.hello` ([toasts](toasts.md)); a `sticky` one with a `record` is the crash banner ([crashes](crashes.md#4-surface)) |
| `agents {}` | daemon | the skills' state changed (set up, updated, declined, skipped, removed): the app asks `agents offer` again and shows or closes its offer ([agent setup](agent-setup.md#3-asking)) |
| `file {content, path, serial, text\|error}` | daemon | a subscribed file was read and differs ([file panes](file-panes.md#2-messages)) |

## 3. Rules

- **Messages from the daemon are handled in order** on the app's main thread; `debug.*` may answer later.
- **The viewer first.** A request about a workspace (its pane, window or task) goes to the app whose place holds it, on this machine or another ([remote workspaces §2](remote-workspaces.md#2-which-app-answers)); the target below answers the rest.
- **Which app.** A request about a task (`screenshot`, `app.front`, `toast`) goes to the app you used last, first among those showing the task; one about a planner, quiz or merge queue pane goes to the app that has it ([remote workspaces §2](remote-workspaces.md#2-which-app-answers)). Anything else goes to the target app.
- **The target app** is this machine's own app while it's attached, never a remote one, whichever is in use. Without it: if an app of this machine has attached since the daemon started, the machine is one with an app and the answer is `no_app`, so the CLI starts it. A machine that has had no app of its own (a Linux machine) has as its target the remote app last used, else the one that attached last. It answers `debug.*`, `kanna PATH`, `task activate` and `task park`, and requests about no task. The reply goes back to whoever asked, and a request an app hasn't answered fails with `app_gone` when that app goes, leaving the others' alone.
- **The daemon decides a terminal's size.** The view asks with `resize`, only for the size it has (a request Ghostty makes for another, such as its 800×600 before the view sizes it, is dropped); the daemon sets the pty's size, and the view takes the size `grid` gives it, in order with the output. With several apps showing a terminal, the app that last used it sets the size and the others draw it at that size ([pane sizes §3](pane-sizes.md#3-several-apps)). A resize beyond 1000 cells a side is refused.
- **Requests for the app** (every `debug.*` the core doesn't answer itself, which is all but `debug.saveState` and `debug.restoreState`) can come from any client. The daemon turns a top-level pane name into its ID, passes the request on and returns the app's reply, so a debug command the app adds needs no change in the daemon. With no target they fail with `no_app`; if the target goes away first, `app_gone`; with no answer within 10 s, `timeout`. The app answers one it doesn't know with kmux's `unknown command`. The app's debug commands: [windows](windows.md#5-debug-commands), [terminal](terminal.md#5-debug-mode).
- **`screenshot` is passed on the same way**, but isn't a debug command, so the app always answers it ([screenshot](screenshot.md)).
- **Debug commands are off by default.** The app answers `debug.*` only when started with `KANNA_DEBUG=1` (the test scripts set it). `debug.snapshot` takes a plain file name and writes a new file in `$KANNA_STATE_DIR` (or `$TMPDIR`); it never overwrites one.
- **Limits:** a line over 16 MiB drops the app; a terminal whose outbox passes 4 MiB before it's sent (an app slower than the program, past the 1s its pty is held for, [input latency §3](input-latency.md#3-the-byte-path)) gets a new snapshot in place of that output, then live output again, so the app may see a terminal's last output in a snapshot just before `exited`; an app that falls 16 MiB behind on output stops getting it and starts its terminals over (snapshot, grid) once it has caught up, and one 64 MiB behind is dropped. All of it is per app: each has its own outbox for a terminal, its own chunk in flight and its own place behind, so a slow app costs only itself. The pty is held only while every app showing the terminal is behind, so a fast app keeps its output live, and the slow one catches up by snapshot.
- **The layout is the daemon's:** it applies every command, from the app as from the CLI, and sends the app the new view ([layout](layout.md)).
- **Screens:** the daemon keeps each terminal's screen with libghostty-vt (`crates/kanna-vt`), fed from the pty, with up to 10 MB of scrollback. `read` answers from it, so it works with the app closed.
- **Queries are answered once, by the daemon.** Cursor position, device status and attributes, modes, size reports and XTVERSION are answered by the daemon's screen, written back to the pty as they're parsed, whether or not the app is attached. The app's surfaces parse the same output but drop their replies, so the program never gets two. Colour queries and scheme reports are answered from the app's `settings` ([terminal](terminal.md)).
- **Attaching:** the daemon takes the snapshot on its main loop under the lock the pty reader feeds the screen and the outbox with, empties that app's outbox and queues the snapshot and `grid` for the app before letting go of it: what the snapshot has isn't sent again, and every later byte follows as `output`. A `grid` after a resize and `exited` are queued the same way, after any output still waiting. The app loads the snapshot (`ghostty_surface_load_snapshot`), then applies the `grid` that follows; both go through the same queue as output, in order. A terminal started again (`restart`, a task started again) is a new terminal with a new ID: the daemon tells the app with `pane`, and the app stops the old surface and attaches a new one to the new ID ([terminal](terminal.md#4-the-apps-terminal-views)).
- **When a snapshot fails:** inside some unfinished sequences (an APC holding a C1 byte) libghostty-vt can't encode one. The daemon then sends nothing for that pane and tries again after the terminal's next output, or when it exits. If the app's surface refuses a snapshot (a full mailbox), it retries every 2 ms; after 250 refusals it goes on with the live output.

## 4. The app starts the daemon

Kanna.app carries the daemon, the keeper and the `kanna` CLI in `Contents/Helpers`, and nothing else has to be run first.

- **The app keeps the daemon's socket** ([daemon socket](daemon-socket.md)): it binds `kanna.sock` itself when nothing answers, or takes a copy of the listener from the daemon's `hello` reply (`keepsSocket`), and hands it to each daemon it starts. While the app runs the socket always answers: a connection made while no daemon runs waits in its queue for the next one.
- **When:** at launch, as soon as nothing answers on the daemon socket; after losing a daemon, at once. At most one start every 10 s, a later one made when it's due. The daemon's lock makes a race harmless: a second daemon on the folder exits ([restarting](daemon-restart.md#1-files-on-disk)).
- **How:** in its own session (`setsid`), so it outlives the app; signals back to their defaults; no descriptors of the app's but the socket's listener, as fd 3; stdin from `/dev/null`, stdout and stderr appended to `daemon.log` in the state folder. It gets the app's environment without `KANNA_*` and `KMUX_*` (only `KANNA_STATE_DIR` and `KANNA_DEBUG` pass), plus `KANNA_SOCKET`, `KANNA_LISTEN_FD=3` and `KANNA_KEEPER` (the bundled keeper). The daemon then starts the keeper.
- **Not after `quit`:** a daemon that is shutting down on purpose says `quit` first, and the app then quits without starting one ([stopping an instance](instance-stop.md)).
- **Quitting the app** leaves the daemon and its terminals running; the next launch attaches to it if it's the same build, and replaces it if not.
- **Why the app and not launchd:** the daemon is needed only when the app or the CLI is, and the app knows the socket and state folder it uses. A launch agent would add install steps and a second definition of both. On Linux, which has no app, systemd starts it ([Linux setup](machine-setup.md#2-the-daemon-unit)), and on a Mac that serves your other machines launchd ([machines §5](machines.md#5-the-app-link-over-the-network)).
- **The first terminal.** When the first attach after launch leaves the layout empty, the app opens a terminal, as kmux opens a window. Reopening the app from the Dock with nothing open does the same. `KANNA_NO_INITIAL_WINDOW=1` turns it off (the e2e scenarios set it).

## 5. Glossary

| Term | Meaning |
|---|---|
| **App link** | One app's connection to a daemon: on the daemon's socket for this machine's app, over the network for another's. |
| **Target app** | The app that gets a request for "the app": this machine's own, or on a machine without one the remote app last used (§3). |
| **Snapshot** | A terminal's whole screen (grid, scrollback, modes, colours, an unfinished sequence) as bytes (GHOSTSNP), sent on attach and saved on disk. |
| **Surface** | One terminal view's Ghostty terminal in the app (GhosttyKit): it draws the screen and handles keys, mouse, selection and clipboard. |
| **Outbox** | The daemon's queue of a terminal's output not yet sent to one app. |
