# Tab Overflow

**Status:** built (2026-12-09) · **Part of:** [Windows](windows.md) · **Mockup:** [`references/mockups/tab-overflow.html`](../../references/mockups/tab-overflow.html) · **Tested:** `swift test --filter TabStripTests`, e2e `tab_overflow`

A tab bar holds any number of tabs. While they fit, each keeps its natural width. As the bar fills, the longest names shrink first, all of them towards a minimum. Past the minimum the tabs scroll sideways under a fade at each edge that hides tabs, + stays at the bar's right edge, and a ⌄ button lists every tab. Whenever the active tab changes it's scrolled fully into view. Before this, tabs past the edge (and the + after them) couldn't be seen or reached.

| Fits | Shrinks | Scrolls (30 tabs, 640 pt) |
|---|---|---|
| ![Six tabs at their natural widths, + after the last](tab-overflow-fits.png) | ![The same six tabs in 760 pt: the long names truncated, zsh whole](tab-overflow-shrink.png) | ![Tabs at their minimum, notes.md active and whole, fades at both edges, ⌄ and + at the right](tab-overflow-scrolls.png) |

![The Desk view: its pages pinned on the left, the tabs scrolled, the ⌄ list open with every tab and their pills](tab-overflow-list.png)

## Contents

1. [How others do it](#1-how-others-do-it)
2. [Rules](#2-rules)
3. [Tab names](#3-tab-names)
4. [How it's built](#4-how-its-built)
5. [Checked by](#5-checked-by)
6. [Rejected](#6-rejected)
7. [Glossary](#7-glossary)

## 1. How others do it

| App | As it fills | Past the minimum | Reaching a hidden tab |
|---|---|---|---|
| Safari | equal widths shrink; pinned tabs stay small at the left | the bar scrolls sideways; + stays at the right | scroll, ⌘⇧], tab overview |
| Chrome | equal widths shrink down to the icon alone | tabs past the edge are cut off (scrolling is newer, and optional) | ⌘⌥→, the tab search ⌄ list |
| Xcode | editor tabs shrink to a minimum | the bar scrolls sideways | scroll, ⌘⇧], Open Quickly |
| Ghostty | macOS window tabs: equal widths shrink | the bar scrolls sideways; + stays at the right | scroll, ⌘⇧], Show All Tabs |

Kanna follows Safari and Ghostty, the macOS way: shrink, then scroll, + always at the right, the active tab kept in view. It adds Chrome's ⌄ list, since 30 tabs of minimum width are a lot of scrolling. Kanna's tabs have no icons and are named after files, so it keeps every name readable rather than shrinking to icons, and keeps natural widths rather than equal ones, so short names like `zsh` don't grow.

## 2. Rules

- **Shrinking:** the names are capped at one width, lowered until the tabs fit in the bar less the +, never below 64 pt. Names shorter than the cap keep their width. The close button and a status pill keep their full size.
- **Scrolling:** past the minimum the tabs scroll sideways with the trackpad or a mouse wheel (a vertical wheel scrolls them too). The scroll stops at each end.
- **Edge hint:** a fade with a thin line covers each edge that has tabs beyond it, and goes when that end is reached.
- **Active tab in view:** whenever the active tab changes (a click, ⌘⇧[ ⌘⇧], a new tab, `kanna open --tab`, an agent's tab, a tab dropped from a drag) or the list of tabs changes, the bar scrolls just enough to show it whole, clear of the fade. The first and last tabs go to the very end.
- **+ and ⌄:** + follows the last tab while the tabs fit and stays at the bar's right edge once they scroll. The ⌄ button shows only while they scroll; it lists every tab in order with its pill, a check on the active one, and picking one selects it.
- **Desk view pages** (Desk, Machines, Builds, Stats, Schedules, Merge queue) stay pinned at the left and never shrink or scroll; the tabs share what's left.
- **Re-laid out** on window resize, on a dock width change, and when a [tabless dock](tabless-dock.md) gains its first tab: the shrink is worked out again, the scroll kept within its ends, and the active tab shown whole.
- **Dragging** ([tab drag](tab-drag.md)): the gap opens in the scrolled tabs, the dragged tab rides within the bar's visible part, and holding it within 28 pt of either edge of the tabs (or past it, over the pages or the +) scrolls the bar that way, faster the closer to the edge, up to 900 pt/s. Reorder, moving between windows and tearing off work as before.

## 3. Tab names

[Tab names](tab-names.md) are mostly file names (`TabBar.swift`, `tab-drag.md`), page titles and pane names. A shrunk name is cut at its end with an ellipsis, as Safari and Chrome cut theirs: files in one area share an extension more often than a prefix, so the start is what tells them apart (`tab-dr…`, `tab-na…`). The 64 pt minimum keeps about ten characters. The full name shows in the tab's tooltip and in the ⌄ list. Two tabs with the same name (`SKILL.md`) look the same, as they do untruncated.

## 4. How it's built

- **`TabStrip`** (`apps/kanna/Sources/KannaWindows/TabStrip.swift`) is the layout, with no AppKit: given each tab's natural name width and fixed extras, the dragged tab and the gap, where the tabs start and the bar's width, it returns each name's width, each tab's place, the viewport, whether it overflows, where ⌄ and + go, and the scroll's clamp, reveal, edge hint and drag edge speed.
- **`TabBar`** (`apps/kanna/Sources/Kanna/Windows/TabBar.swift`) holds the pages, a clipped viewport with the tabs on a strip inside it that moves by the scroll offset, the two fades, ⌄ and +. It lays out again on `show`, a gap change and a width change. Its gap, span and frame answers are in the bar's own coordinates, so `TabDrag` and pane drops read them as before.
- **Edge scroll** is a timer in the bar on the main run loop's common modes, started by `TabDrag` while the cursor is near an edge; each step it scrolls and asks the drag to place its gap again.
- **`debug.tabbar`** (window, `size`, `wheel` lines, `pick` from the list) returns the offset, viewport, fades, the list and each tab's frame and whether it shows whole.

## 5. Checked by

- **`TabStripTests`:** natural widths; widest names shrink first; the minimum and scrolling; the pill's room; reveal clear of the fades and at the ends; every tab reachable by scrolling; the scroll's ends; a wider bar clamps the offset; gaps; drag edge speed; pinned pages.
- **e2e `tab_overflow`:** 30 tabs in a 520 pt window, the active one whole after each `kanna open --tab`; the ⌄ list has all 30; wheel-scrolling from end to end shows every tab whole; picking from the list, ⌘⇧[ ⌘⇧] and a click keep the active one whole; narrower and wider windows; a drag of the first tab onto the last.

## 6. Rejected

- **Equal widths** (Safari, Chrome): short names would widen and long ones truncate sooner.
- **Shrinking to icons** (Chrome): Kanna's tabs have none, and a name is all that tells them apart.
- **A ⌄ list alone** (an overflow menu with no scrolling): hidden tabs couldn't be dragged to or dropped on.
- **Scroll arrows:** the trackpad, wheel, ⌄ list and keyboard already reach every tab; arrows take room from the tabs.

## 7. Glossary

| Term | Meaning |
|---|---|
| **Viewport** | The part of the bar the tabs scroll in: between the pinned pages and ⌄ / +. |
| **Offset** | How far the tabs are scrolled, 0 at the first tab. |
| **Fade** | The gradient over an edge of the viewport with tabs beyond it. |
