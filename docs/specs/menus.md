# Menus and shortcuts

**Status:** built; Reload replaces Restart (2026-10-14); the Pane menu grouped (2026-11-11); the standard Mac items (Minimize ⌘M, Hide ⌘H, …) added (2026-12-10) · **Reference:** kmux ([`references/kmux`](../../references/kmux/docs/kmux-spec.md) §5) · **Part of:** [Windows, Tabs and Splits](windows.md)

Kanna's menus and shortcuts are kmux's ([its spec](../../references/kmux/docs/kmux-spec.md) §5), with the shortcut the user's Ghostty config binds to the same action where there is one (`new_split:right`, `goto_split:next`, `toggle_split_zoom`, `new_tab`, `next_tab`, `increase_font_size:1`, `copy_to_clipboard`, …):

## Contents

1. [The menus](#1-the-menus)
2. [Rules](#2-rules)
3. [Reload, not Restart](#3-reload-not-restart)
4. [The Pane menu](#4-the-pane-menu)
5. [The standard Mac items](#5-the-standard-mac-items)

## 1. The menus

| Menu | Items |
|---|---|
| Kanna | About Kanna; Check for Updates… or Install Update X.Y.Z… ([auto update](auto-update.md#2-what-you-see)); Install Kanna's Skills… or Update Kanna's Skills, only while one is on offer or after Don't Install ([agent setup](agent-setup.md#3-asking)); Agent Accounts ▸; Services ▸; Hide Kanna ⌘H, Hide Others ⌥⌘H, Show All; Quit Kanna ⌘Q (no New Instance, unlike kmux) |
| File | New Desk ⌘N ([tasks](tasks.md#2-how-tasks-are-made)), Open Recent ▸ (recent projects, latest first, then Clear Menu: [recent projects](recent-projects.md)) |
| Edit | Undo ⌘Z, Redo ⇧⌘Z, Cut ⌘X, Copy ⌘C, Paste ⌘V, Delete, Select All ⌘A (sent to whatever has focus); Find… ⌘F, Find Next ⌘G, Find Previous ⇧⌘G; macOS's own AutoFill, Start Dictation and Emoji & Symbols |
| Pane | New Pane ▸ (New Web / iOS Pane Right and Below, New Markdown Pane Right… and Below…); Split Right ⌘D, Split Down ⇧⌘D, Next Pane ⌘], Previous Pane ⌘[, Zoom Pane ⇧⌘↩, Move Pane to New Window, Close Pane ⌘W; Open URL… ⌘L, Back, Forward, Reload ⌘R, Comments, Home ⇧⌘H ([§4](#4-the-pane-menu)) |
| View | New Tab ⌘T, Next Tab ⇧⌘], Previous Tab ⇧⌘[ (from a Desk's docked pane they switch the shown tab and focus stays in the docked pane; from a tab's pane focus moves into the new tab), Zoom In ⌘+, Zoom Out ⌘−, Actual Size ⌘0 (a markdown pane's text size, which lays the page out again ([markdown zoom](markdown-zoom.md)), a web pane's magnification, or a terminal's font size; a pinch magnifies markdown and web pages without laying them out again), Overview; Enter Full Screen ⌃⌘F (Exit Full Screen while it is) |
| Task | Show Desk / Show Active Task ⌘., Move to Shelf, the Desk view selection's items with ↩ and ⌘↩, Desk Task 1 ⌘1, 2 ⌘2 ([Desk view](desk-view.md), [Desk view keys](desk-keys.md)) |
| Window | Minimize ⌘M (Minimize All ⌥⌘M with ⌥ held), Zoom (the window's, not a pane's; Zoom All with ⌥); macOS's tiling items (Fill, Center, Move & Resize ▸, Full Screen Tile ▸); New Window (no shortcut: ⌘N is New Desk), Close Window ⇧⌘W, Move Tab to New Window, Assign Window to Task ▸, Free Window; Next Window ⌘\`, Previous Window ⇧⌘\` (its key equivalent `~` with ⌘, which AppKit matches: [Desk windows](desk-windows.md#4--and-)); Bring All to Front (Arrange in Front with ⌥); Remove Window from Set, when macOS has the window in a set; and the list of windows ([§5](#5-the-standard-mac-items)) |

## 2. Rules

- **Menu commands act on the window in front,** as in any Mac app: the window AppKit has as key, and that window's focused pane, so ⌘W in one window never reaches another's pane (a Desk's planning terminal included). When AppKit has none (a `--bg` app), it's the window the app last had in front, by its own record; never the daemon's, which has no key window ([the app owns the physical layout](physical-layout.md)). Pane, tab and window cycling go in reading order and wrap; zoom is the window's mode: while it's on, the focused pane fills the window wherever focus goes, until ⇧⌘↩ ([zoom](zoom.md)). A new web pane starts with its URL selected for editing; a new markdown pane asks for a file; a new iOS pane opens Settings.
- **Ghostty keybindings** that no menu item takes reach the app as actions: `new_split`, `goto_split` (previous, left and up go back; the rest forward), `toggle_split_zoom`, `new_tab`, `goto_tab` (next, previous), `new_window`, `close_window`, `goto_window`, and `close_surface` (closes the pane). The pane the key was typed in is focused first. `GhosttyRuntime` passes them on (`onAction`, `onClose`); the app decides.
- **Right-clicking a pane** opens the Pane menu for it (it takes focus first): in a terminal unless its program uses the mouse, below Copy and Paste (Copy greyed out without a selection; the right-click keeps it); below WebKit's own items in a web pane, below the text items in a markdown pane, alone in an iOS pane.
- **Instances** ([CLI](instances.md)): unlike kmux, Kanna has no New Instance menu item: kmux used one to work on another project, and in Kanna that's a Desk (File → New Desk). Instances are a developer and testing tool, reached through dev builds and `kanna --instance`. An instance other than the default one shows its name in its window titles (`Tab 1 — w1 · work`) and at the top of the Kanna menu; the name comes from the socket's folder, as the daemon's does.
- **Greyed out, never hidden,** where an item doesn't apply to the focused pane, as in any Mac menu bar: Open URL… on anything but a web pane; Back and Forward on anything but a web, markdown or code pane; Reload on anything but a web or diff pane; Comments on anything but a web or markdown pane; Home on anything but an iOS pane with its screen; Move Pane to New Window on a frozen pane; Close Pane on a docked pane; Next Pane, Previous Pane and Zoom with no pane focused. The menu keeps its shape whatever has focus, so an item is always where the hand expects it.

## 3. Reload, not Restart

The Pane menu has **Reload ⌘R**, for web panes only: it calls the page's own reload, so the pane stays on the page it's on. It replaced Restart ⌘R, which ended a pane's program and ran its command again; Kanna decided this first, and kmux followed (its PR #1).

```mermaid
flowchart LR
    K["⌘R"] --> W{"focused pane"}
    W -->|web| R["the page reloads in place"]
    W -->|"terminal, markdown,<br/>code, iOS"| T["greyed out; a terminal<br/>gets ⌘R like any key"]
    C["kanna restart PANE"] --> D["daemon: the pane's command<br/>runs again"]
```

- **Why no restart on a key:** in a terminal it would end an agent or a shell's program without asking. Restarting a command pane is `kanna restart`, which is deliberate.
- **A task's agent** restarts into its conversation: once it has started, its pane's command is the agent's resuming one ([which agents resume](tasks.md#which-agents-resume)).
- **An exited docked pane** comes back with `kanna restart` ([docked pane](docked-pane.md)).

## 4. The Pane menu

Three groups, from what makes a pane to what acts on the focused one:

```
Pane
├─ New Pane                      ▸  New Web Pane Right
│                                   New Web Pane Below
│                                   New iOS Pane Right
│                                   New iOS Pane Below
│                                   New Markdown Pane Right…
│                                   New Markdown Pane Below…
├─ ─────────────
├─ Split Right                ⌘D
├─ Split Down                ⇧⌘D
├─ Next Pane                  ⌘]
├─ Previous Pane              ⌘[
├─ Zoom Pane                 ⇧⌘↩
├─ Move Pane to New Window
├─ Close Pane                 ⌘W
├─ ─────────────
├─ Open URL…                  ⌘L
├─ Back
├─ Forward
├─ Reload                     ⌘R
├─ Comments
└─ Home                      ⇧⌘H
```

- **New Pane ▸** holds the six non-terminal panes, which have no shortcut; a terminal split stays at the top level with its ⌘D and ⇧⌘D.
- **Every pane's commands** come next: they apply whatever the focused pane is.
- **The focused pane's type's commands** come last, together: web (Open URL…, Back, Forward, Reload, Comments), markdown and code (Back, Forward; markdown's Comments), diff (Reload), iOS (Home). The ones the focused pane's type doesn't have are greyed out ([§2](#2-rules)).
- **Shortcuts** are unchanged by the grouping; `debug.menu` lists the submenu's items under the menu `New Pane`, and e2e `windows_tabs_ui` checks the Pane menu's order.

## 5. The standard Mac items

The items every Mac app has, where a stock AppKit app has them and with its shortcuts, checked against Apple's [menu bar guidelines](https://developer.apple.com/design/human-interface-guidelines/the-menu-bar) and TextEdit:

| Item | Does |
|---|---|
| Minimize ⌘M | the window in front goes to the Dock; its Dock tile, its entry at the foot of the Window menu, or a click on Kanna's Dock icon when no window of Kanna's shows bring it back |
| Minimize All ⌥⌘M | every window of Kanna's to the Dock (the alternate of Minimize, shown with ⌥ held) |
| Zoom | the window's zoom, as the green button with ⌥ held: the window fills the screen and back; AppKit adds Zoom All as its ⌥ alternate. **Zoom Pane** ⇧⌘↩ in the Pane menu is Kanna's own ([zoom](zoom.md)); the two are named apart so neither reads as the other |
| Enter Full Screen ⌃⌘F | the window in front takes a Space of its own, as the green button does; 🌐F (fn-F) does the same, an alternate AppKit adds beside it. In View, where Apple puts it |
| Bring All to Front | Kanna's windows in front of other apps', minimized ones staying in the Dock |
| Hide Kanna ⌘H, Hide Others ⌥⌘H, Show All | as in any app; Home in the Pane menu is ⇧⌘H, so they don't clash |
| Services ▸ | macOS's services for the selection |
| The list of windows | `NSApp.windowsMenu`: AppKit lists every window (`~ — Desk`, `mini — win-1`) at the foot of the Window menu, and adds its own items to it: the tiling items after Zoom, Arrange in Front, Remove Window from Set |

- **The menu wins over the pane with the keyboard,** as in Terminal and Ghostty: a terminal never sees a menu's shortcut (⌘M, ⌘H, ⌥⌘M, …), even with a program that asks for every key (the kitty keyboard protocol). A web page gets ⌘ keys first, so a web app keeps its own, except the system items' (⌘M, ⌥⌘M, ⌃⌘F, ⌘H, ⌥⌘H, ⌘Q), which the menu takes before the page, `preventDefault` or not (`NSMenu.performSystemKeyEquivalent`, called from the web view's `performKeyEquivalent`).
- **Undo and Redo** go to whatever has the keyboard: a field you're typing in (a tab's name, say) undoes its typing; a web page or a text view, its own.
- **They act on the window in front** ([§2](#2-rules)): AppKit's key window (an About panel or a file dialog too), else the window the app last had in front. After a minimize AppKit makes the next window that shows key, so menus and shortcuts act on it.
- **Minimized Desks** behave as any minimized window: Next Window and Previous Window skip them ([Desk windows](desk-windows.md#4--and-)), and `kanna screenshot` draws their panes off-screen ([screenshot](screenshot.md)).
- **Left out on purpose:**
  - *Settings… ⌘,*: Kanna has no settings window; its settings are files (`kanna config`, [settings](settings.md)).
  - *File → Close ⌘W, Save, Print*: ⌘W is Close Pane and ⇧⌘W Close Window, as Terminal and Ghostty have them; a pane has nothing to save, and nothing in Kanna prints.
  - *Paste and Match Style, Spelling and Grammar, Substitutions, Transformations, Speech*: no rich text, and panes type to programs, not documents.
  - *Show Tab Bar, Show All Tabs, Merge All Windows*: Kanna's tabs are its own, not AppKit's (`tabbingMode` is disallowed).
  - *A Help menu*: there's no help book; macOS's menu search would be its only item.
- **Checked by** e2e `window_menu`: the Window, app, View, Edit and Pane menus' items, order and shortcuts; ⌘Z and ⇧⌘Z in a tab's name field; ⌘M pressed in a terminal whose program asks for every key minimizes its window and the program gets nothing; reopening the app (`debug.reopen`, the Apple event a click on the Dock icon sends) and the window's Window menu entry each bring it back; Window → Zoom zooms the window and no pane; ⌘M in a web page that takes every ⌘ key with `preventDefault` still minimizes; on a Desk, ⌘M in the planning terminal minimizes the Desk alone, ⌘\` skips the Desk, and its Window menu entry brings it back; Minimize All minimizes both and reopening brings one back without opening another window. Full Screen, Bring All to Front and Hide aren't run there: each would take the screen of whoever runs the tests.
