# Terminal preedit

**Status:** built · **Tested:** e2e `ime_preedit_edges` · **Part of:** [terminal](terminal.md#4-the-apps-terminal-views) · **Fix in:** [Ghostty fork](ghostty-fork.md#4-kannas-fixes) `kanna4`

While an input method composes (Japanese, Chinese, Korean), the text it hasn't committed yet, the **preedit**, is drawn over the terminal at the cursor. Ghostty draws it. Kanna's part is handing it over: `TerminalSurfaceView.setMarkedText` passes the marked text to `ghostty_surface_preedit`, and the renderer draws it on its next frame.

![Preedit "kあ" over 日本abc at column 3](terminal-preedit.png)

## Contents

1. [How a row with preedit is drawn](#1-how-a-row-with-preedit-is-drawn)
2. [The crash of 2026-12-01](#2-the-crash-of-2026-12-01)
3. [What guards the row rebuild](#3-what-guards-the-row-rebuild)
4. [Tests](#4-tests)

## 1. How a row with preedit is drawn

```mermaid
flowchart LR
    IM["input method"] -->|"setMarkedText"| V["TerminalSurfaceView"]
    V -->|"ghostty_surface_preedit"| S["Surface.preeditCallback<br/>renderer state"]
    S --> R["renderer thread<br/>updateFrame → rebuildCells"]
    R -->|"each dirty row"| RR["rebuildRow<br/>skips the preedit's cells"]
    R -->|"after the rows"| P["addPreeditCell<br/>per codepoint"]
```

- **Where:** the preedit starts at the cursor, on the cursor's row, and only while the cursor is in the viewport. Wider than the space left, it shifts left so its end is the last column; wider than the row, its first codepoints are dropped (`Preedit.range`).
- **The row under it:** `rebuildRow` walks the row's cells left to right beside the font shaper's output for the row's runs (a run is a stretch of cells shaped together in one font and style). The cells under the preedit are skipped. At the first cell after the preedit, the walk catches the shaper up: it finds the run holding that cell and steps through that run's shaped cells to the first one at or after it.
- **Shaped cells are sparse:** a run's shaped cells exist only for cells that have a glyph. The right half of a wide character (its spacer tail) has none.

## 2. The crash of 2026-12-01

Kanna Staging 4.1.4-staging.1 aborted on its renderer thread while the user was typing Japanese: `index out of bounds` in `rebuildRow` (crash record `20261201T072112.378Z-app.json`, report `Kanna-2026-12-01-162119.ips`). Every terminal's view went with it.

The catch-up step had no bound. When the preedit ends on the left half of a wide character that is the last glyph of its run, the first cell after the preedit is that character's spacer tail, which has no shaped cell. The step walks off the end of the run's shaped cells:

| column | 0 | 1 | 2 | 3 | 4 | 5 | 6 |
|---|---|---|---|---|---|---|---|
| row | 日 | (tail) | 本 | (tail) | a | b | c |
| run | 1 | 1 | 2 | 2 | 3 | 3 | 3 |
| shaped cell | 0 | | 0 | | 0 | 1 | 2 |
| preedit `k`, cursor at 2 | | | **k** | first after | | | |

A cursor starts a run of its own, and the font changes at `a`, so run 2 is `本` alone, with one shaped cell, at column 2. The walk looks for one at column 3 or later and reads index 1 of 1. `ime_preedit_edges` reproduces it on the build that crashed: `panic: index out of bounds: index 1, len 1` for preedit `k` at column 3 (counting from 1).

It takes committed wide text right of the cursor that ends a run: editing in the middle of a Japanese line, or an agent's input box. Upstream Ghostty's `main` (a3d8530d2, 2026-12-01) has the same loop, so the fix is Kanna's commit on `kanna4`, 7d7b0b79b.

## 3. What guards the row rebuild

A Zig safety check that fails (an index out of bounds, `unreachable`, a failed `assert`) panics, and in Ghostty's ReleaseSafe build a panic aborts the process: the app, with every terminal's view. Nothing can catch it on the renderer thread. So the row rebuild guards itself:

- **Every index into a run's shaped cells is bounded** by their length. The catch-up step stops at the end of the run; the next cell then takes the next run, as any cell past a run's end does.
- **The shaper's order is checked, not asserted.** `rebuildRow` relies on shaped cells never falling behind the cell it draws. That was an `assert`; it is now `error.ShaperCellBehind`, returned like the row's other errors. `rebuildCells` already catches a row's error: it logs `error building row` and clears that row. A broken row draws blank for a frame instead of taking the app down.
- **The edges are tested** through the surface's API, below.

Other index bugs in the renderer would still abort the app. Rejected guards:

- **ReleaseFast:** no bounds checks, so the same bug reads past the buffer and corrupts memory instead of stopping.
- **A panic handler that parks the renderer thread:** the thread dies holding the draw mutex, and the main thread's next draw of that surface waits on it forever: the whole app hangs instead of crashing.
- **Each surface's renderer in its own process:** would contain it, at the cost of rebuilding how GhosttyKit draws into a view.

## 4. Tests

`ime_preedit_edges` (in `scripts/e2e/terminal.sh`) drives preedit as an input method does, through `debug.terminal`'s `preedit` (which calls `setMarkedText`, and `unmarkText` for an empty one), over a terminal whose program prints whatever escape sequences the scenario sends. After each step it checks the app is still running. It covers:

- every column of a row of `日本abc…`, with preedits `k`, `kあ`, `あ`, `あい`, `日本語`, `kかkか`;
- the last row, at the second-to-last column, and a preedit wider than the row;
- output moving the cursor under a preedit while it composes;
- resizing the window with a preedit up;
- the alternate screen, and leaving it with a preedit up.
