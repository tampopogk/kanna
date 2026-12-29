# Windows, Tabs and Splits

**Status:** built ([plan](../plans/mux-build.md) M4, track A) · **Builds on:** [layout](layout.md) · **Reference:** [kmux's spec](https://github.com/tampopogk/kmux/blob/main/docs/kmux-spec.md) §3–§6 · **Related:** [menus](menus.md), [docked pane](docked-pane.md), [zoom](zoom.md)

Kanna.app's windows behave as kmux's: any number of windows, each with a tab bar and the active tab's splits; menus, shortcuts, clicks and drags as kmux's. The views are ported from kmux's app (`WindowController`, `TabBar`, `PaneView`, `Dragging`, `Shortcuts`); what changes is that the layout comes from the daemon and their actions go to it.

## Contents

1. [Views draw the daemon's layout; actions go to it](#1-views-draw-the-daemons-layout-actions-go-to-it)
2. [What the app keeps](#2-what-the-app-keeps)
3. [Windows, tabs, panes](#3-windows-tabs-panes)
4. [Terminal views](#4-terminal-views)
5. [Debug commands](#5-debug-commands)
6. [Checked by](#6-checked-by)
7. [Glossary](#7-glossary)

## 1. Views draw the daemon's layout; actions go to it

The views never keep a copy of the layout. The daemon sends the `layout` view of every window after every change ([layout](layout.md)), and the app draws it with its own physical state laid over it. A user action is one of two kinds:

| Kind | Examples | Goes to |
|---|---|---|
| **A command** | a click into a pane; select, rename, reorder or tear off a tab; focus, zoom, next or previous pane, tab or window; move a pane; drag a split's divider; Split Right / Down, New Tab, New Window, new web, markdown and iOS panes, Close Pane, × on a tab, Close Window, the red button | the daemon, as the CLI's commands (`focus`, `zoom`, `resize`, `rename-tab`, `move`, `move-tab`, `open`, `close`) |
| **Physical** | a window moved, resized or brought forward; the docked pane's divider dragged; ⌘+ and ⌘− in a markdown, code or diff pane | the app alone: kept in `app-state.json` ([2](#2-what-the-app-keeps)) |

Commands go through the daemon because the layout is the task's, not an app's: a task arranges its tabs with the app closed, and every client sees the same layout ([presentation layers](presentation-layers.md)). While a click's `focus` is on its way, the app draws the clicked pane focused, so a view sent before the daemon had it doesn't move focus back.

```mermaid
flowchart TB
    subgraph A["Kanna app"]
        UI["windows, tab bars, panes<br/>(Swift, from kmux)"]
        PH[("app-state.json<br/>frames · window order<br/>dock widths · text sizes")]
        UI <-->|"reads, writes"| PH
    end
    subgraph D["daemon"]
        CORE["kanna-mux core"] --> OWNER["LayoutOwner"]
    end
    UI -->|"open, close, focus, zoom, resize,<br/>rename-tab, move, move-tab"| CORE
    OWNER -->|"layout: every window"| UI
    classDef kanna fill:#2f6f4f,stroke:#6fcf97,color:#ffffff
    classDef kmux fill:#2f4f8f,stroke:#7fa7ff,color:#ffffff
    class UI,PH kanna
    class OWNER,CORE kmux
```

```mermaid
sequenceDiagram
    participant U as user
    participant W as window
    participant D as daemon
    U->>W: ⌘D
    W->>D: open {type: term, split: right, window: win-1}
    D->>W: layout (the view)
    Note over W: draw win-1, term-4 attached
    U->>W: ⌘] (next pane)
    Note over W: draw term-1 focused, term-1 first responder
    W->>D: focus {pane: term-1}
    D->>W: layout (the view)
    U->>W: drag the divider
    W->>D: resize {tab: tab-1, path [], index 0, share 1/3}
    D->>W: layout (the view)
    U->>W: move the window
    Note over W: frame kept in app-state.json
```

## 2. What the app keeps

| State | Kept | Laid over the view |
|---|---|---|
| Window frames | by window ID; a window goes back to its frame if that is still on a screen, and a new one cascades from the frontmost | `frame` |
| The docked pane's width, when dragged | by workspace (a lead's by its window), with the layout's width it was dragged from, so it outlives the agent's terminal starting again | `dock.width`, `lead.width`, a Desk task's agent's `width`, while the layout's width is still the one it was dragged from |
| Which window is in front, and the order | by window ID, newest in front, as `order`; after a restart the windows come forward in that order ([the app owns the physical layout](physical-layout.md)) | the app's key window |
| Text size, page zoom | text size by pane, for markdown, code and diff panes; page zoom (a pinch) by markdown pane ([markdown zoom](markdown-zoom.md)); 1 isn't kept | the pane's view opens at them |
| Its Desk windows | each one's ID (`d1`, …), project, the workspace it shows and its planner; when each of the Desk's tasks was last active on this Mac, and their order by that; the next Desk number ([the app and the Desk](app-desk.md)) | the app composes a Desk window from them |

`app-state.json` is in the daemon's state folder (`$KANNA_STATE_DIR`, or the socket's folder), saved half a second after a change and on quit, written atomically with mode 0600; `--fresh` starts without it and `KANNA_NO_STATE=1` neither reads nor writes it. Entries for panes, workspaces and windows the daemon no longer has are dropped when the app attaches.

The `layout` view is `{windows: [{id, title, tab, tabs: [{id, title, panes}], focused, zoomed, root, lead, workspace}], workspaces: [{id, where, dock, leftAt, windows, panes, title, tab, tabs, focused, zoomed, root}]}`: every window and every workspace, their tabs and panes, the tree to draw (the zoomed pane alone when zoomed; nothing when the docked pane is) with each split's shares and pane types, and a workspace's docked pane (`{pane, type, edge, width, name}`). The app adds its Desks, as windows with `desk`, `dock`, `shows`, `planner` and `project`, and the strip, from its own records. It's what to draw, not what a client sees (`list` shows names and fractions).

## 3. Windows, tabs, panes

![A window: its tab bar, and the active tab's two panes split side by side (with a docked pane on the left)](zoom-splits.png)

- **Windows:** each window of the model is an `NSWindow` with a `WindowController`. Windows that leave the model close; new ones open cascading from the frontmost; a saved window goes back to its frame if that is still on a screen. The title is the active tab's: `store.rs — win-1`. Which window is in front is the app's, not the daemon's ([the app owns the physical layout](physical-layout.md)): a new window, ⌘\` and `kanna focus` bring one forward, or with `--bg` just behind the front app's window, and the app records it. Kanna comes in front of another app only when you ask (a click, the Dock, ⌘Tab, `kanna` run outside Kanna): what an agent or the daemon does stays behind the app you're in ([physical layout §5](physical-layout.md#5-kanna-comes-in-front-of-another-app-only-when-you-ask)). The red button closes the window and its panes. The app stays open with no windows, and the Dock icon then opens a terminal in a new window. Quitting leaves every terminal running.
- **Tabs:** each is named after the pane it was made with until it's renamed ([tab names](tab-names.md)). A click selects (a move of 5 pt first starts a drag); a double-click renames (Enter or clicking away saves, Escape cancels; keyboard focus stays in the field while it's open); a drag moves it live, as in Safari and Chrome, to a gap in any window's tab bar or, outside every window, into a new window there ([tab drag](tab-drag.md)). Right-click: Move Tab to New Window, Close Tab. More tabs than fit shrink, then scroll, with a ⌄ list of them all ([tab overflow](tab-overflow.md)).
- **Panes:** a pane shows a focus outline only in the key window and only with more than one pane in its tab, its exit code (`exited (3)`) or failure (`failed: …`), and a grip drawn only under the mouse. Dragging a divider snaps to ¼ ⅓ ½ ⅔ ¾ within 1.5 %, keeps both panes at least 80 px, and shows both shares (`1/4 | 3/4`). Dragging the grip docks the pane on the nearest edge of another pane, swaps it with one (the middle 40 %), moves it into a tab or onto + (a new tab), or, outside every window, into a new window there, sized as a torn-off tab's is ([tab drag](tab-drag.md#2-rules)), with kmux's hints. A click focuses the pane under it; keyboard input follows the model's focused pane.
- **Who has the keyboard:** the model's focused pane, taken from no one, from another pane, or, until a pane of the window has once had it, from whatever AppKit chose. When an active app's window first becomes key, AppKit hands the keyboard to the window's first key view (on an empty Desk, the tab bar's Desk tab), before the planning terminal is there, so a new Desk's planning terminal takes it from that tab as soon as it's shown. After that, a view you chose keeps it (a page tab, reached with Tab), and a field you're typing in (search, a tab's name) always does. A terminal draws its cursor focused even when it doesn't have the keyboard, so the cursor alone doesn't show who does. That is for a focus change that comes from the daemon (`kanna focus`, a task starting, another client). The user's own move of focus (⌘] and ⌘[, Ghostty's `goto_split`; ⌘\` and ⇧⌘\`, Ghostty's `goto_window`) is different: it draws the new focus at once and gives that pane's key view the keyboard, whatever had it (a field, a view you chose, another pane, in a tab or docked), then tells the daemon, so the outline and the keyboard end on the same pane. A pane's **key view** is what takes its keys: a terminal's surface, a web page, a markdown or code text view, either column of a diff, an iOS pane; "another pane" means one of those. The decision for daemon focus is `Keyboard.moves` in `KannaWindows`.
- **Light and dark:** the window's own parts follow the app's appearance as it changes: a colour given to a layer is resolved for the view's current appearance and given again when it changes, since a layer keeps the colour it was handed.
- **Menus and shortcuts:** [menus](menus.md).

## 4. Terminal views

A terminal's surface is made the first time its pane is on screen, and stays (attached to the daemon, drawing its output) until the pane leaves the layout, so switching tabs shows a live screen at once; a terminal in a tab never shown since launch keeps the size its pty has. A Desk window also holds, hidden and attached, the agent of each of its project's tasks on the Desk but not active, or running on the Shelf, at the size it would have on the Desk, so it runs at that size ([pane sizes](pane-sizes.md)). Web, markdown and iOS views start when the daemon says `start` ([app panes](app-panes.md)) and are placed when shown. How the surfaces behave: [terminal](terminal.md).

## 5. Debug commands

With `KANNA_DEBUG=1`; the daemon passes them to the app, turning a top-level `pane` name into its ID; nested ones are resolved by the app ([app link](app-link.md#3-rules)).

| Command | Does |
|---|---|
| `debug.key {key, pane?, real?}` | a key press (`cmd+shift+d`, `cmd+]`, `return`, `left`, a letter) in the window in front ([physical layout §3](physical-layout.md#3-the-window-in-front-in-the-app)), or in `pane`'s terminal: with ⌘, ⌃ or ⌥ the window and then the main menu get it as a key equivalent first, as AppKit does; otherwise (or if nothing takes it) the window's first responder. `real: true` sends it, and its key-up, through `NSApp.sendEvent`, AppKit's own dispatch, so a shortcut AppKit doesn't match isn't taken; its key-down is made from a `CGEvent`, as a key press is, so the menu matches it by key code (`delete` and `backspace` 51, `forward-delete` 117), where an `NSEvent.keyEvent` would match by characters |
| `debug.click {tab, clicks?}`, `{pane, at?: [x, y]}`, `{…, button}` | clicks a tab (2 clicks: rename) or a point in a pane (from its top left). In a `--bg` app the click goes to the view under the point as it would in the key window. `button` 3 or 4 is the mouse's back or forward button; `button: 1` doesn't open the right-click menu (it would block) but answers its items: `{menu: [titles]}`, empty on a terminal whose program takes the mouse, as a right-click there opens no menu |
| `debug.drag {pane, to}`, `{tab, to}`, `{divider: pane, at}` | kmux's: a drag replayed along scripted points, with no hint shown; `to` is `{pane, x, y}` (fractions from the top left), `{tab}`, `{plus: window}` (whose window comes to the front first) or `{outside: true}`; a tab's `cancel: true` presses Escape at `to`, and its `fill: true` first sizes the tab's window to its screen; `divider` is the divider after that pane, moved to `at` of the pair |
| `debug.menu` | every menu item: `{menu, item, shortcut}` |
| `debug.reopen` | sends the app the reopen Apple event, as a click on its Dock icon does ([menus §5](menus.md#5-the-standard-mac-items)) |
| `debug.about` | the text of the open About panel: `{lines}` |
| `debug.view` | the view the app draws: the daemon's `layout` with the app's physical state laid over it ([2](#2-what-the-app-keeps)) |
| `debug.pinch {pane, steps?, at?, drift?}` | a trackpad pinch over a markdown or web pane, at the middle or `at`, the fingers moving by `drift` each event; the zoom after each step, a markdown pane's top line and laid-out width, and a web pane's position |
| `debug.wheel {pane \| statsTable + window, delta?, delta_x?, count?, every_ms?}` | `count` scroll-wheel events of `delta` pixels (`delta_x` sideways) over a pane, or over a table of a window's Stats tab brought to the middle of the page, `every_ms` apart, as a trackpad scroll sends them; a markdown pane's scroll after, or the Stats page's scroll `before` and after and the table's sideways `side` |
| `debug.drop {pane, files \| image \| text}` | a drop on a terminal: file paths, a PNG or TIFF file's data, or text, as a drag would bring them |
| `debug.stats` | the app's pid and memory footprint |
| `debug.app` | the app's pid, bundle and windows, and `frames`: each window's frame on screen `[x, y, w, h]` |
| `debug.app {keyview: true}` | from then on, each new window that still has no first responder after the run-loop pass that made it gets its first key view, as AppKit does when an active app's window becomes key (`--bg` apps are never active) |
| `debug.snapshot {window?, path?, marker?}` | any window (default: the one in front), with each pane's `notice`, the window's tab titles and the tab bar's drawn colour |
| `debug.text {pane?}` | also the surface's `columns` and `rows` |
| `debug.desk {window?}` | also `responder` (the first responder's class), `keyboard` (the pane whose view holds it, or null), `highlighted` (the panes drawn with the focus outline) and `key` (the window is AppKit's key window; a `--bg` app's never is, so it draws no outline) |

## 6. Checked by

`crates/kanna-mux` owner tests (`view`, a divider's `resize`, `auto` splits) and `windows_tabs_ui`, `resize_arrange`, `drag_panes_tabs`, `chrome_and_drops` of `scripts/e2e-kanna.sh`: menus and shortcuts split, tab, zoom, cycle and close; clicks select, rename and focus; dividers snap; `auto` follows the pane's shape; Ghostty's split navigation and font size; frames come back; the app outlives its last window; panes and tabs dragged everywhere (`tab_drag`: [tab drag](tab-drag.md#5-checked-by)); the tab and pane menus; a new Desk's planning terminal has the keyboard though AppKit gave it to the Desk tab (`new_desk`, and `KeyboardTests`); every window drawn with its tab bar and dividers; the tab bar's colour in dark, light and dark again; `desk_window_cycle`: real ⌘\` and ⇧⌘\` presses go between a Desk and a free window ([Desk windows](desk-windows.md)); `pane_cycle_keyboard`: on a Desk with a docked agent and a tab split into a terminal, a markdown and a code pane, real ⌘] and ⌘[ key presses round the panes leave the focused pane holding the keyboard (typed text reaches each terminal), also when starting from a tab being renamed (which `kanna focus` leaves alone) or from the Desk view's search.

## 7. Glossary

| Term | Meaning |
|---|---|
| **Key window** | The window in front, the app's alone: AppKit's key window, else the app's record of the one it last had in front ([the app owns the physical layout](physical-layout.md)). Shortcuts and menus act on it. The daemon has none, and a CLI command with no target acts on its caller, or is refused ([the CLI acts on its caller](cli-caller.md)). |
| **Tab bar** | The row of tabs under each window's title bar, with × and +. |
| **Divider** | The line between two panes of a split; dragging it moves the split between them. |
| **Grip** | The handle at the top of a pane, seen only under the mouse; dragging it moves the pane. |
| **Drop hint** | The highlight showing where a dragged pane will land. |
| **View (of the layout)** | What the app draws: every window with its tabs and the tree on screen, from the layout model. |
