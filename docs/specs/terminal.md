# Terminal Behaviour

**Status:** built ([plan](../plans/mux-build.md) track C) · **Builds on:** [the app link](app-link.md) · **Reference:** kmux, and Ghostty's macOS app where kmux does nothing · **Related:** [terminal links](terminal-links.md)

Everything a terminal pane does in kmux works in Kanna.app, although the pty lives in the daemon and not in the app. kmux's own handling is small: it loads Ghostty's config, keeps a shell's folder (OSC 7) as the pane's cwd, and leaves the rest to Ghostty. Kanna does the same, and where kmux does nothing (bells, notifications, cursor shapes, link checks) it does what Ghostty's macOS app does.

## Contents

1. [The program's state in the daemon, the user's in the app](#1-the-programs-state-in-the-daemon-the-users-in-the-app)
2. [The config](#2-the-config)
3. [What each behaviour does](#3-what-each-behaviour-does)
4. [The app's terminal views](#4-the-apps-terminal-views)
5. [Debug mode](#5-debug-mode)
6. [Decided](#6-decided)
7. [Not done; checked by](#7-not-done-checked-by)
8. [Glossary](#8-glossary)

## 1. The program's state in the daemon, the user's in the app

A terminal has two copies of its screen: the daemon's (libghostty-vt, always there) and the app's surface (GhosttyKit, only while shown). Each behaviour belongs to the copy that is there when it's needed:

- **The daemon** answers the program and remembers what must outlive the app: queries (including colours), modes, the cwd, the scrollback, what `read` returns. So a program gets the same answers with the app closed, and a relaunched app gets the same screen back.
- **The app's surface** does what a person sees or touches: drawing, the selection, keys and IME, the mouse, the clipboard, links, the bell, notifications, progress. It runs Ghostty's own code for these, with Ghostty's rules, and its replies to the program are dropped (the daemon answered already), except for what only it can say: keys, paste, mouse and focus reports, and the answer to an OSC 52 read, which go to the pty as `input`.

```mermaid
flowchart LR
    P["program<br/>(in the keeper's pty)"] -->|output| D["daemon screen<br/>libghostty-vt"]
    D -->|"replies: queries, colours,<br/>scheme reports"| P
    D -->|"snapshot, output"| S["app surface<br/>GhosttyKit"]
    S -->|"input: keys, paste, mouse,<br/>focus, OSC 52 answer"| P
    S -->|"resize (view or font size)"| D
    CFG["Ghostty config<br/>+ light/dark appearance"] --> S
    CFG -->|"settings"| D
    S --> U["what the user sees:<br/>clipboard, links, bell,<br/>notifications, progress"]
    D --> L["kanna workspace list --json (cwd) · kanna read"]
    classDef kmux fill:#2f4f8f,stroke:#7fa7ff,color:#ffffff
    classDef ext fill:#6b4f2f,stroke:#e0a960,color:#ffffff
    class D,S kmux
    class P,CFG,U,L ext
```

## 2. The config

The app loads Ghostty's config as kmux does (`ghostty_config_load_default_files`, then the files they include, then `finalize`), so a Kanna terminal looks and behaves as the user's Ghostty does. `KANNA_GHOSTTY_CONFIG=FILE` loads that one file (and the files it includes) instead of the default files: `scripts/e2e-kanna.sh` points it at an empty file in each scenario's state folder, which a scenario fills to set its own theme, so no user config (on macOS, also `~/Library/Application Support/com.mitchellh.ghostty/config`, read after the XDG one) reaches a test. Ghostty's `reload_config` (⌘⇧, by default) reloads it; a conditional theme (`theme = light:…,dark:…`) follows the app's light/dark appearance. Named themes come from the user's themes folder, an installed Ghostty.app, or the few Kanna.app ships, and the app logs Ghostty's config diagnostics ([Ghostty's resources](ghostty-resources.md)):

```mermaid
sequenceDiagram
    participant M as macOS
    participant A as Kanna.app
    participant G as GhosttyKit
    participant D as daemon
    participant P as program
    P->>D: ESC[?2031h (report scheme changes)
    M->>A: appearance → dark
    A->>G: set color scheme dark (app and every surface)
    G->>A: CONFIG_CHANGE (the dark theme's config)
    A->>D: settings {foreground, background, palette, scheme: dark, …}
    D->>D: every screen: default colours, scheme
    D->>P: ESC[?997…n scheme report, dark (only to programs that asked)
    P->>D: OSC 11 ? (background colour)
    D->>P: OSC 11 reply, rgb:… (from the dark theme)
```

**`settings`** ([app link](app-link.md#2-messages)) carries the foreground, background, cursor colour, the 256-colour palette, the scheme, the cursor style and blink, and the grapheme width method. The daemon keeps the last one in `terminals/settings.json` (0600), so a restarted daemon answers colour queries the same way before the app is back, and applies it to every screen, new or restored (default colours, cursor and mode defaults, scrollback limit). The cursor colour isn't readable from a config, so the app takes it from a live surface's defaults.

## 3. What each behaviour does

| Behaviour | kmux | Kanna | Checked by |
|---|---|---|---|
| Colour queries (OSC 4, 10, 11, 12), DECRQSS cursor style | Ghostty's pty answers from the theme | the daemon answers from `settings`, with or without the app | kanna-vt tests, `terminal_behaviour.rs`, `terminal_colours` |
| Light/dark | Ghostty's theme switch | the same, and the daemon reports the scheme to programs that set mode 2031 | `terminal_behaviour.rs`, `terminal_colours` |
| Shell folder (OSC 7) | the pane's cwd: `list`, restart, restore | the daemon parses it (`file://` on this host, or `kitty-shell-cwd://`) and sets the pane's cwd: `list`, `restart` | `terminal_behaviour.rs`, `cwd_title` |
| Title (OSC 0/2) | not shown | kept on the surface (`onTitle`, for the tabs should they want it); not shown | `cwd_title` |
| Copy, paste, selection, bracketed paste | Ghostty's | Ghostty's; ⌘C/⌘V, the selection clipboard is the app's own | `clipboard` |
| OSC 52 | read only during input events (so in effect never), write allowed | Ghostty's rules: `clipboard-read` (ask), `clipboard-write` (allow), with a sheet when asked; plus Ghostty's unsafe-paste check | `clipboard` |
| Mouse reporting, selection, scrolling | Ghostty's | Ghostty's; reports go to the pty as `input` | `mouse_keys_focus` |
| Keys, IME, kitty keyboard | Ghostty's | Ghostty's ([4](#4-the-apps-terminal-views)); the program's keyboard mode is in the snapshot, so it survives a relaunch; preedit: [terminal preedit](terminal-preedit.md) | `mouse_keys_focus`, `ime_preedit_edges` |
| Focus reporting (mode 1004) | Ghostty's | the surface reports focus in and out on every change, and again to a snapshot loaded with the mode on; the mode is in the snapshot | `mouse_keys_focus`, `agent_focus` |
| Cursor shapes, link hover | Ghostty's macOS app sets them; kmux doesn't | the app sets the mouse cursor Ghostty asks for and a pointer over a link | by hand (`debug.terminal` reports `hoveredLink`) |
| ⌘-click a link | Ghostty's fallback opener: anything | web, mail and plain documents only ([terminal links](terminal-links.md)) | KannaLinks tests, `links_bell_notify` |
| Bell | nothing | Ghostty's `bell-features`: system beep, the Dock's attention request | `links_bell_notify` |
| Desktop notifications (OSC 9, OSC 777) | nothing | Ghostty's (`desktop-notifications`, its rate limit), posted with UserNotifications | `links_bell_notify` |
| Progress (OSC 9;4) | nothing | kept on the surface (`onProgress`) | `links_bell_notify` |
| Font size (⌘+, ⌘−, ⌘0) | the surface's grid changes, and its pty with it | the surface asks the daemon for the new grid (`resize`), as a view resize does | `resize_arrange`, `font_size_scrollback` |
| Synchronized output (mode 2026) | Ghostty's | Ghostty's; a snapshot taken mid-update ends it after Ghostty's timeout | by hand |
| Scrollback | Ghostty's `scrollback-limit-bytes` (50 MB default) | the daemon keeps 10 MB, no line limit; `read --lines` | kanna-vt tests, `font_size_scrollback` |
| Search | none | none, as kmux | — |
| Dropping files, images or text | Ghostty's: file paths, shell-escaped and space-separated, or the text, pasted | the same, plus what Ghostty drops: a file promise (a screenshot's thumbnail, Mail, Photos) is saved and an image with no file (a browser's) is written as a PNG, both in `$TMPDIR/kanna-drops`, and its path pasted, so an agent in the pane gets the image. A drop is a paste: bracketed paste and the unsafe-paste question apply as for ⌘V, and a path with a control character in its name is written as `$'…'` with `\xHH` escapes, so no name can run a command | KannaDrop tests, `chrome_and_drops` (`debug.drop`) |

## 4. The app's terminal views

- **Typed text goes out as key events.** Committed text is sent as the key event's text, as Ghostty's app does; `ghostty_surface_text` is the paste path and would wrap every keystroke in bracketed-paste markers. A lone control character is reported without Control, function-key private-use characters aren't text, and text starting with a control character or DEL is dropped so the encoder works from the key code (Shift+Return reaches kitty-keyboard programs as `CSI 13;2u`).
- **The clipboard follows Ghostty's rules**, not kmux's; the app only supplies the clipboard and the confirmation sheet.
- **A pane has focus when it holds the keyboard in the app's key window:** its surface is its window's first responder, and the window is the app's key window as [physical layout](physical-layout.md) resolves it (AppKit's key window when it's one of Kanna's, else the front of the app's record). Every other surface is told it's unfocused. The surface is told when it's made, on becoming or resigning first responder, when it moves window, and after every render and key-window change (`GhosttyRuntime.syncFocus`), so a task made active, parked, zoomed, shown again or moved to another window reports the change; Ghostty sends the report only when the surface's focus changes. Switching to another app keeps the record's front window, so an agent watched from another app keeps animating.
- **A new surface reports its focus to the program.** A surface starts out focused; the app sets its real focus when it's made, before the daemon's snapshot arrives, and the fork reports that focus when a loaded snapshot has focus reporting on, as Ghostty does when a program turns it on. Without it, a relaunch or a re-made surface would leave the program with the last report it had, often focus-out, while its pane is shown focused (Claude stops its spinner). `ghostty_surface_set_occlusion` with visibility false stops the renderer updating at all, so `KANNA_IGNORE_OCCLUSION=1` (the test scripts) keeps hidden windows drawing. It turns off WebKit's own occlusion detection in web panes too (`_setWindowOcclusionDetectionEnabled:`): without it a web pane in a covered window keeps the last frame it drew and stops committing layers after a zoom or a scroll, so a snapshot shows a blank or stale page while its script reports the new scroll.
- **`screenshot` and `debug.snapshot` capture with `CGWindowListCreateImage`**, drawing terminals hidden from Ghostty first, so an occluded window's come out legible ([screenshot](screenshot.md#3-how-its-built)).
- **Keeping the surface right across a snapshot** (the Ghostty fork, `kanna4`): loading a snapshot replaces the surface's terminal, so the fork keeps what belongs to the surface and not to the program: whether it's focused and visible (focus reports stay correct), the config's cursor style and colours (unless the program chose its own), and the image limits. A widening resize keeps the scrollback inside its byte limit, so a snapshot after it loads whole. A font size change asks the host for a new grid instead of resizing the surface's own terminal, which only the daemon's resize may do.
- **A 2 pt side margin of Kanna's own.** Every terminal pane (a docked agent, the planning terminal, a terminal tab) keeps 2 pt clear on its left and right, on top of Ghostty's `window-padding-x` (2 pt by default, so 4 pt in all); top and bottom stay as Ghostty pads them. The margin is the surface's current background colour (the theme's, light or dark, or what a program set with OSC 11), at the config's `background-opacity`, so the text looks inset rather than framed.

  | Dark | Light |
  |---|---|
  | ![A terminal pane in a dark theme, its text inset from the pane's left edge](terminal-margin-dark.png) | ![The same pane in a light theme](terminal-margin-light.png) |

  `TerminalSurfaceView` is the pane's view and takes every event; Ghostty gets an inner canvas view inset by the margin, which it makes layer-hosting and draws into. The surface's size and scale come from the canvas, so the grid and the pty's columns are computed from the area inside the margin, and mouse positions and the IME's caret rect are converted through the canvas, so clicks, selection, links and the cursor line up with the cells (a click in the margin is a click left of the first column). The outer view's layer is the margin, recoloured when the surface reports a colour change, the config changes, or the appearance flips. It's done in the view rather than by raising `window-padding-x` because libghostty's API can't read the user's padding to add to it.
- **Kanji follow the user's language order** (the fork, `kanna4`). Unicode gives Chinese, Japanese and Korean one codepoint for each Han ideograph, and each language draws many of them its own way (直 骨 海 角 刃 show it), so the font a kanji falls back to must be chosen by the user's preferred languages: with en, ja, ko a Japanese font, with Chinese first a Chinese one. Ghostty asks CoreText for that (`CTFontCreateForString`, which reads the languages), but only once nothing already loaded has the glyph. Its other fallback search, for any codepoint the main font lacks, knows nothing of languages: it ranks the fonts that have the codepoint by monospace, then style, then glyph count. A big CJK font often wins it for a common symbol, and that font then draws every later kanji.

  | What a search for the codepoint picks, without languages (this Mac, macOS 27.2.1) | Its languages |
  |---|---|
  | `‟ ↳ ⇢ ≲ ∷ ∆` and 136 more: **JCsmPC** (PCMyungjo, a font macOS 27 downloads as an asset) | ko |
  | `∰ ∿ ⊎` and 136 more: **ArialUnicodeMS** | ja, ko, zh |
  | 18 others: **STHeitiSC**; 3: **PingFangHK**; 2: **STSongti-TC** | zh (and ja for STHeiti) |
  | `· … → ✓ ● ★ あ 「`: **BIZ UDGothic** | ja |
  | 直 骨 海 角 刃 asked of CoreText by language: **Hiragino Sans** (en, ja, ko); **PingFang SC** (with `-AppleLanguages '(zh-Hans)'`) | ja; zh-Hans |

  In Kanna itself, built with the fork's resolver change turned off, `cjk_fonts_japanese_first` and `cjk_fonts_chinese_first` print the symbol row and then the kanji, and `debug.terminal` reports all five kanji in JCsmPC, Korean forms, with Japanese first and with Chinese first alike. The fonts built into Ghostty play no part: libghostty embeds JetBrains Mono and the Nerd Font symbols, Ghostty.app ships no other font files, and Kanna's GhosttyKit embeds the same two, none of them with a kanji.

  In Kanna every surface with the same font config shares one font grid for the app's life, and agents print arrows and symbols all day, so one of these is loaded long before anyone types Japanese. From then on every kanji, typed or printed, preedit or committed, is drawn in it. The preedit is no different from committed text: both ask the same grid (`addPreeditCell` → `SharedGrid.renderCodepoint` → `getIndex`), which caches the face for each codepoint. Ghostty.app has the same code (the fork's `src/font` is Ghostty 1.4.0's, and Ghostty's `main` hasn't changed it since); it differs only in which symbols reach it before a kanji does. Claude Code's thinking spinner (`· ✢ ✳ ✶ ✻ ✽`) is what does it in Kanna: `debug.terminal` reports `✽` in JCsmPC, so once any agent thinks, every later kanji in every terminal is Korean until the app quits, and agents think long before anyone types Japanese. A freshly launched Ghostty.app does the same (`printf '✽\n直骨海角刃\n'` draws 刃 in its Korean form); it is right only when a Japanese font was loaded first, by Japanese typed or printed since it launched. What isn't the cause: the app bundle (a probe app with Kanna Staging's bundle id and `Info.plist`, with and without `CFBundleDevelopmentRegion`, with and without `LANG`, picks Hiragino for the kanji like a bare process) and the locale `src/os/locale.zig` sets.

  The fork's fix: the codepoints whose glyph depends on the language (the Han ideographs in every block, kana, CJK punctuation and symbols, fullwidth forms; `CoreText.choosesByLanguage`) always get their fallback from `CTFontCreateForString`, and they are matched only against the fonts the config names and against fallback faces chosen that way (`Collection.getIndexByLanguage`, `Entry.by_language`), never against a face a symbol brought in. Every other codepoint still takes any face already loaded. A font the user names (`font-family`, `font-codepoint-map`) still wins. The languages are read when the app starts: a change in System Settings applies after a relaunch, as in other apps.

  Kanna's own panes don't need it: the code, diff and Markdown panes draw with AppKit's text system, whose fallback follows the language order for each run of text (Hiragino for the same kanji after the same symbols with en, ja, ko; PingFang with Chinese first). The web panes draw what the page says.
- **Surfaces** are made when a pane is first shown and kept while it's in the layout ([windows](windows.md#4-terminal-views)). An exited surface stays, showing its last screen, until the pane's program starts again: then the app gives the pane a new surface and attaches it as a new pane's, keeping the pane's place, focus and keyboard. The old one can't be reused: Ghostty closes an exited surface on a typed key instead of sending it, and it keeps the old program's modes (mouse reporting, keyboard protocol, bracketed paste). The app knows the program started again because it's a new terminal with a new ID: the daemon sends the pane's record with its new `terminal`, and the app attaches a new surface to it ([presentation layers](presentation-layers.md#3-ids)).

## 5. Debug mode

`KANNA_DEBUG=1` turns on the `debug.*` commands and puts a small **Debug** label at the right of each window's title bar; the terminals work as usual, on the system clipboard, so a Kanna someone uses can run with it.

`KANNA_TEST_EFFECTS=1`, which only `scripts/e2e-kanna.sh` sets, makes a surface act on nothing outside the app: the clipboard is a private pasteboard (`dev.kanna.debug.<pid>`), and links, bells and notifications are recorded, not opened, rung or posted; confirmation sheets are answered no. It's one variable for all of these, since each would reach the user's desktop from a test. The app reads it; the daemon doesn't need it.

`debug.terminal {pane, clipboard?, action?, preedit?, zoom?, scroll?, click?, appearance?, fonts?}` sets them up (`scroll` counts as use, as a scroll gesture does, [pane sizes §3](pane-sizes.md#3-several-apps); `preedit` is marked text, as an input method sets it, and `""` unmarks it) and reports the surface: the view's grid (`cols`, `rows`), the terminal's as the daemon last set it (`grid`), cell size, title, hovered link, selection, background colour, the pane's width, the grid's inset and width in points, the backing scale and the margin's colour, clipboard, links with their decisions, what was opened, bells, notifications, progress, settings and focus. `fonts: ROW` adds, for each cell of that row of the view, the PostScript name of the face it's drawn with (`null` for an empty cell or a sprite; a cell under the preedit reports the preedit's), from the fork's `ghostty_surface_cell_font`, and `fontLanguages`, the CJK languages each of those faces names.

## 6. Decided

| Decision | Chosen | Why |
|---|---|---|
| Who answers the program | the daemon, for everything it can; the surface only for keys, mouse, focus, paste and OSC 52 reads | one answer, the same with the app closed |
| Clipboard reads | Ghostty's `clipboard-read` (ask), not kmux's input-event check | kmux's check refuses every OSC 52 read; Ghostty's asks the user, and the config can allow or deny |
| Bell, notifications, cursor shapes, links | as Ghostty's macOS app | kmux does nothing for them; Ghostty's app is the reference for terminal behaviour |
| Links | web, mail and plain local documents; every other scheme, and anything that could run code, refused | terminal output is untrusted; a confirmation is one click from running a handler the program chose |
| Scrollback | 10 MB, no line limit | the limit can't be read from a config through libghostty's API, and every snapshot crosses the app link and is saved; 10 MB is Ghostty's default |
| Titles | kept, not shown | kmux doesn't show them; the tabs can |
| Side margin | 2 pt of Kanna's own each side, added to Ghostty's padding, in the terminal's background colour; set by insetting Ghostty's view, not by its config | panes sat tight against their edges; the user's Ghostty config stays theirs, and libghostty can't report its padding to add to |
| CJK fallback fonts | chosen by the user's language order for every codepoint whose glyph depends on the language, in the fork's font resolver, never taken from a fallback face another codepoint loaded | the shared font grid keeps whatever a symbol loaded; setting bundle keys or languages in Kanna wouldn't change that, and Ghostty.app has the same flaw |
| Surfaces | made when a pane is first shown, kept while it's in the layout | focus, mouse and keyboard modes are the surface's, and a tab switch shows a live screen |

## 7. Not done; checked by

**Not done:** OSC 5522 (kitty's clipboard protocol) gets only part of its replies; kitty graphics aren't in a snapshot, so images go when the app relaunches; an empty OSC 7 is ignored; a title isn't shown again after a relaunch until the program sets it.

**Checked by** `crates/kanna-vt/tests/terminal.rs` (colour answers, scheme reports, cursor defaults, title and cwd changes, snapshots after widening), `crates/kanna-daemon/tests/terminal_behaviour.rs` (colour queries from the app's theme, also after a restart; scheme reports; the shell's folder in `list`), `apps/kanna/Tests/KannaLinksTests` (every link rule), `apps/kanna/Tests/KannaDropTests` (escaping dropped paths), and of `scripts/e2e-kanna.sh`: `terminal_colours` (theme and light/dark, with screenshots; Ghostty's named themes, from Kanna.app and from Ghostty.app; the margin follows the background in both schemes), `cwd_title`, `clipboard` (⌘V in a pane and in a docked one, OSC 52, selection), `system_clipboard` (with `KANNA_DEBUG=1` and no `KANNA_TEST_EFFECTS`, the surface reads the system clipboard and ⌘V pastes it, without writing it), `mouse_keys_focus` (kitty keys, mouse and focus reports after a relaunch), `agent_focus` (a mock agent with mode 1004 is told focus in and out as its task is made active, given a tab, zoomed, parked, shown again, unzoomed, left for another task, left for another key window, and after a relaunch with its task zoomed), `font_size_scrollback` (also the side margin: the grid's inset, its columns from the area inside it, the margin's pixels in the background colour, and a marker's glyphs where the inset grid puts them), `links_bell_notify` (links, bell, notifications, progress), `chrome_and_drops` (dropped files and images), `task_restart_typing` (typing into an agent's pane after its task stops and starts again, also across a daemon restart), `cjk_fonts_japanese_first` and `cjk_fonts_chinese_first` (the app started with `-AppleLanguages`; symbols that pull CJK fonts in are printed first, then 直骨海角刃, committed and as preedit, must be in a face whose languages are Japanese and not Chinese, or Chinese), and the fork's `getIndex picks a Han ideograph's fallback by language` (Zig).

## 8. Glossary

| Term | Meaning |
|---|---|
| **Surface** | One terminal view's Ghostty terminal in the app (GhosttyKit): it draws the screen and handles keys, mouse, selection and clipboard. |
| **Settings (terminal)** | What the app's Ghostty config says about colours, scheme, cursor and graphemes, sent to the daemon so it can answer programs. |
| **OSC** | Operating System Command: an escape sequence a program writes to set or ask for something (title, folder, colours, clipboard, links, notifications). |
| **OSC 52** | The escape sequence a program uses to read or write the clipboard. |
| **Light/dark scheme** | Which of a conditional theme's two halves applies; follows the app's appearance and is reported to programs that ask (mode 2031). |
