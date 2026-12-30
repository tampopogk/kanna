# Web, Markdown and iOS Panes

**Status:** built ([plan](../plans/mux-build.md) M3) · **Builds on:** [the app link](app-link.md), [layout](layout.md) · **Related:** [code viewer](code-viewer.md), [doc markup](doc-markup.md)

A web, markdown or iOS pane is a record in the daemon's layout and a view in each app: a web pane's URL (and whether it keeps history), a markdown pane's file and the commit it marks changes since ([markdown diff](markdown-diff.md)), whether either is open for comments (`kanna markup`), the agent pane that opened a doc for comments ([doc markup](doc-markup.md)), an iOS pane's app and device, saved in the saved layout. The daemon's `kanna-mux` core gives them their IDs, checks and answers every command about them as kmux does (`open`, `navigate` with its history, `close`, `restart`, `list`), and tells the app to show them. A markdown pane has the [overview](markdown-overview.md) down its right edge, and draws tables as [markdown tables](markdown-tables.md) says. A pinch zooms a markdown page and ⌘+ and ⌘− change its text size ([markdown zoom](markdown-zoom.md)). A markdown file's front matter (the `---` block at its top) shows as a YAML code block on the same lines. A markdown, code or web pane keeps one back and forward history across types, and follows a doc's link to a page (or a page's link to a doc) in place ([pane history](pane-history.md)).

## 1. The daemon keeps the records; the app shows them

The records are content of the task's workspace ([presentation layers](presentation-layers.md)): they live in the daemon with the layout, whether or not an app is attached. Every change to a record goes through the daemon's core and comes back to the app, so there is one writer.

```mermaid
sequenceDiagram
    participant A as Kanna app
    participant D as daemon core
    participant C as kanna CLI
    A->>D: app.hello
    D->>A: ok, panes (every record), the layout
    C->>D: open web URL
    D->>A: start {pane: record}
    A->>D: update {pane, state: running}
    D->>C: ok, running
    A->>D: update {pane, url} (the page moved)
    D->>A: pane {pane: record}
    A->>D: update {pane, title} (its title loaded)
    D->>A: pane {pane: record with title}
    Note over A: the layout names the pane's tab after it
```

## 2. Messages

| Message (app link) | From | What it says |
|---|---|---|
| `app.hello {pid}` | app | the reply lists every pane, terminals and records; the app shows each record it doesn't show yet, and reports the state of each it does |
| pane tables (`panes` in the hello reply) | daemon | records: `{id, name, type}` plus the state file's fields (`url`, `history`; `path`, `zoom`, `agent`; `app`, `device`; `cmd`, `cwd` for terminals) |
| `start {pane: record}` | daemon | show this pane (`open`, `restart`, `navigate`, `debug.restoreState`), replacing any view it had |
| `stop {pane}` | daemon | the pane closed, or is about to start again |
| `update {pane, state?, error?, url?, title?, device?, zoom?}` | app | the view is `running` or `failed` (with `error`); the page moved (`url`, applied as kmux's page moves, history included); the page's title changed (`title`, `""` for none: it names the pane's tab, [tab names](tab-names.md)); the simulator chosen; the markdown zoom |
| `pane {pane: record}` | daemon | the record after an `update` |
| requests (`{id, cmd, args}`) | app | `navigate` from the views (the URL editor, a markdown or page link, with `type` when it goes to another type, back and forward), answered as any client's ([pane history](pane-history.md)) |
| `debug.web`, `debug.md`, `debug.ios` (with an `id`) | daemon | kmux's commands for these panes (the page's URL as its machine names it, `loaded` as WebKit loaded it through a [port tunnel](port-tunnels.md) or `kanna-file:`, and its text; the rendered markdown; a tap or Home on the simulator), passed on like `debug.text` |

## 3. Rules

- **Starting:** a web pane reports `running` as soon as its view loads the URL (a server that isn't up yet shows a notice and is retried, as kmux); a markdown pane once the daemon sends its file's text (`failed`: "No such file"; [file panes](file-panes.md)); an iOS pane once the simulator is booted, the app launched and the screen attached (up to 180 s). `open` waits for that, as kmux.
- **With the app closed** `open web|md|ios`, `navigate`, `close` and `restart` work, and the pane is `running` at once: an app shows it when it attaches. `send`, `send-key` and `read` answer `wrong_type` for them; `debug.web|md|ios` fail with `no_app` (the CLI starts the app, [layout](layout.md#5-the-cli-starts-the-app)).
- **When the app goes away** the panes stay; one still starting counts as running, so an `open` waiting for it finishes.
- **After a relaunch** the app gets the records in the hello reply and shows them: pages load at their URL (cookies and logins stay in WebKit's store; the daemon still has each pane's back and forward lists, [pane history](pane-history.md)), files reopen at their zoom, iOS panes find their device (still booted) and attach to its screen, launching the app only if it isn't running. After a daemon restart the views are untouched: the daemon restores the records from `layout.json` as running, and the app reports the state of each view it still shows.
- **Hidden isn't gone:** the app keeps a pane's view while the pane is anywhere it keeps: a window's tabs, a Desk task's workspace, a running Shelf task, and a Desk's planner workspace, whose tabs a docked task hides. It drops a view when the pane leaves all of them, and starts it again from the daemon's record when the pane comes back to one.
- **A pane starts when it's placed, not only when it opens:** the app keeps every pane's record from the hello, `start` and `pane`, and after each layout starts the panes it now has a place for and hasn't started. A task picked from another machine's own Desk arrives by a layout alone, with no `start` ([remote workspaces §4](remote-workspaces.md#4-the-audit)).
- **kmux's commands are kmux's:** there is no `web.*` namespace; `debug.web`, `debug.md` and `debug.ios` are kmux's, and Kanna follows them.
- **The iOS screen** comes straight from the simulator (Xcode's private CoreSimulator and SimulatorKit frameworks, as kmux); `simctl` boots, installs and launches. Kanna never shuts a simulator down.

## 4. Checked by

All of kmux's protocol cases also pass through the daemon and the app link (the test app reports every pane running at once). `crates/kanna-daemon/tests/panes.rs` checks every pane type with no app, updates, the app's requests and an app that goes away; `web_md_ios_panes` of `scripts/e2e-kanna.sh` checks the real views: a page and a markdown file open, `navigate` with history, `list` and `navigate` with the app closed, both back after a relaunch and untouched by a daemon restart, and, when an iPhone simulator is already booted, an iOS pane running and reattached after a relaunch. `restored_panes_draw` checks that a planner's markdown tab and markdown (plain and mermaid), web, code and diff panes in windows draw (a screenshot with ink, and the doc's text) after a layout change while a task hides the planner's tabs, after a relaunch, and after the app and daemon both restart.
