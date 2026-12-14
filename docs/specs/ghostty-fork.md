# Ghostty Fork

**Status:** decided (2026-10-16) · **Part of:** [the app link](../kanna-spec.md#45-the-app-link) · **Pinned in:** `scripts/env.sh` (`KANNA_GHOSTTY_COMMIT`)

Kanna builds both Ghosttys it uses, libghostty-vt in the daemon and GhosttyKit in the app, from the `kanna4` branch of [jemdiggity/ghostty](https://github.com/jemdiggity/ghostty/tree/kanna4): Ghostty's `main` plus Kanna's own commits (external I/O, snapshots). Kanna follows upstream by **merging Ghostty's `main` into `kanna4`**, never by cherry-picking what it needs, so `kanna4` stays upstream plus a short list of Kanna commits.

## Contents

1. [Following upstream](#1-following-upstream)
2. [Rules](#2-rules)
3. [Why](#3-why)
4. [Kanna's fixes](#4-kannas-fixes)

## 1. Following upstream

```mermaid
gitGraph
    commit id: "upstream main"
    branch kanna4
    commit id: "external I/O"
    commit id: "snapshots"
    checkout main
    commit id: "upstream work"
    commit id: "OSC 7501"
    checkout kanna4
    merge main id: "merge main"
    commit id: "pin in env.sh"
```

```sh
git -C ~/work/ghostty fetch upstream main
git -C ~/work/ghostty worktree add ../ghostty-merge -b kanna4-merge kanna4
git -C ~/work/ghostty-merge merge upstream/main     # resolve, then zig build test-lib-vt and zig build test
# in kanna-v4: KANNA_GHOSTTY_COMMIT=<the merge> in scripts/env.sh, then
GHOSTTY_SOURCE_DIR=~/work/ghostty-merge scripts/build.sh
cargo test, scripts/e2e-kanna.sh
git -C ~/work/ghostty push origin kanna4-merge:kanna4
```

## 2. Rules

- **Merge, don't cherry-pick:** one merge of `main` brings the change Kanna wants with everything it was built on, and the next merge doesn't conflict with a copy of it.
- **A merge that doesn't build is fixed in the merge commit,** so every `kanna4` commit builds. Where upstream adds a field Kanna's own code must fill (a snapshot load's stream handler, say), the merge fills it as upstream's own code does.
- **Zig follows Ghostty:** `KANNA_ZIG_VERSION` and its four SHA256s in `scripts/env.sh` match the merge's `minimum_zig_version` in `build.zig.zon`, moved in the same Kanna commit as the pin. Ghostty 1.4 needs Zig 0.17.
- **Push only after Kanna passes** against the merge: `cargo test` and the e2e scenarios, since a new Ghostty changes every terminal. `kanna4` only moves forward (no force-push): a pinned commit must stay fetchable.
- **Kanna's commits on `kanna4` are for Kanna;** what upstream should have goes upstream as a Ghostty PR.
- **`zig build test` on a Mac without Xcode's package access** fails only at Ghostty's own macOS app (xcodebuild), which Kanna doesn't build; the Zig tests are what count.

## 3. Why

The protocols Kanna reads (OSC 9;4 progress, [OSC 7501 program status](agent-status.md#3-the-report-osc-7501)) and fixes to the terminal keep landing in Ghostty's `main`. A cherry-pick brings one without what it builds on (OSC 7501 needed hand edits around the XTCHECKSUM options `kanna4` lacked), and every one makes the next merge harder. Following `main` keeps `kanna4` easy to rebase onto, and Kanna on the Ghostty everyone else tests.

## 4. Kanna's fixes

Fixes to Ghostty's own code that `kanna4` carries ahead of upstream. Each is a commit of its own on `kanna4`, offered upstream as a PR; once upstream has it, the next merge of `main` takes upstream's and the row goes.

| Commit on `kanna4` | Fixes | Upstream | Spec |
|---|---|---|---|
| 7d7b0b79b | renderer: preedit ending on the left half of a wide character walked past a run's shaped cells (`index out of bounds` in `rebuildRow`) | not fixed in `main` a3d8530d2; no PR yet | [terminal preedit](terminal-preedit.md) |
| f8d6d9d40 | font: a CJK fallback (Han, kana, CJK punctuation, fullwidth forms) is chosen by the user's languages (`CTFontCreateForString`) and never taken from a fallback face a symbol loaded, which drew kanji in a Korean or Chinese font with Japanese first | not fixed in `main`; no PR yet | [terminal](terminal.md#4-the-apps-terminal-views) |
