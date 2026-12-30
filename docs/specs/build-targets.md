# Build Targets

**Status:** built · **Tested:** `scripts/test-teardown.sh`, `scripts/test-store.sh`, `scripts/test-volume-drop.sh`, `scripts/test-targets.sh` · **Related:** [build store](build-store.md) · **Builds on:** [build speed](build-speed.md), [settings](settings.md) · **Why:** each checkout's `target/` grows to 10 GB, and 57 task worktrees filled the internal disk until a task stopped; on 2026-12-03, with `targets` set, the internal disk still had 6.5 GiB free of 460, and 71 GB sat in worktrees: iOS builds, plain `cargo` and `swift` runs, builds without the volume, and ended tasks' output ([§4](#4-what-stays-on-the-mac))

Build outputs can live on another volume, such as an external SSD: all of every checkout's except the app it runs, which stays on the internal disk. Sources stay where they are.

## Contents

1. [Where `target/` lives](#1-where-target-lives)
2. [Rules](#2-rules)
3. [Removing a task](#3-removing-a-task)
4. [What stays on the Mac](#4-what-stays-on-the-mac)
5. [Without the volume](#5-without-the-volume)
6. [Report, move and sweep](#6-report-move-and-sweep)

## 1. Where `target/` lives

Set `targets` in `build.local.json` at the root of the main checkout to a folder on that volume:

```json
{ "targets": "/Volumes/VHS/kanna-targets" }
```

| File | Tracked | Holds |
|---|---|---|
| `build.json` | yes | the repo's defaults: `free`, the GB [eviction](build-store.md#5-eviction) keeps free (100) |
| `build.local.json` (main checkout) | no, ignored | this Mac's: `targets`, and any key of `build.json` to override |

```mermaid
flowchart LR
    subgraph I["internal disk: ~/work/kanna-v4/target/"]
        A["Kanna.app<br/>(the app, daemon, keeper run here)"]
        G["ghosttykit, ghostty-vt/HOST (links)"]
        M["release, kanna-build, ghostty-source,<br/>ghosttykit-build, debug, … (links)"]
    end
    subgraph WI["internal disk: …/.kanna-worktrees/task-1dfb12c2/target/"]
        WA["Kanna.app, e2e-kanna"]
        WL["debug, kanna-build, signed, … (links)"]
    end
    subgraph V["/Volumes/VHS/kanna-targets"]
        MM["kanna-v4/_main/release, kanna-build, …"]
        T1["kanna-v4/task-1dfb12c2/"]
        S["_shared/ (build store)"]
    end
    M -->|symlink each| MM
    WL -->|symlink each| T1
    T1 -->|"build-kanna-app.sh copies the binaries"| WA
    MM -->|"build-kanna-app.sh copies the binaries"| A
    G -->|symlink| S
    WI -->|"ghosttykit, ghostty-vt: links"| S
```

| Drive | Main builds | A worktree's Ghostty and dependencies |
|---|---|---|
| plugged in | on the volume; Ghostty linked from `ROOT/_shared` | links into `ROOT/_shared`; compiles from `ROOT/_shared/sccache` |
| unplugged | from scratch, in real folders on the internal disk, Ghostty included (into the main checkout's `target/_shared`) | the same, from the main checkout's `target/_shared` |

## 2. Rules

- **The build lives on the volume; only what runs is copied back.** Every checkout keeps on the internal disk `target/` itself, its `*.app` bundles, its `e2e-*/` folders (an e2e instance's output), the store links `ghosttykit` and `ghostty-vt/`, and in the main checkout `_shared/` (the [build store](build-store.md) while the volume is unplugged). Every other folder in it becomes a symlink to `ROOT/REPO/_main/NAME` in the main checkout, `ROOT/REPO/WORKTREE/NAME` in a worktree (the main checkout's folder name, then the worktree's), including ones a later build makes. So does `apps/kanna/.build`, SwiftPM's folder for a plain `swift build` or `swift test`, as `ROOT/REPO/WORKTREE/swiftpm`. `build-kanna-app.sh` builds `target/Kanna.app` by copying the binaries out of the profile folder, so the app, daemon and keeper always run from the internal disk, and the drive dropping out never takes an instance, its keeper and its terminals with it ([build store](build-store.md#6-running-off-the-volume)).
- **Built Ghostty is built once per pin** in the [build store](build-store.md) (`ROOT/_shared`), which the main checkout and worktrees link to (`target/ghosttykit`, `target/ghostty-vt/TRIPLE`). Both are static libraries linked into the app, so a built `Kanna.app` needs nothing from the volume.
- **The `kanna` on your PATH** should be `target/Kanna.app/Contents/Helpers/kanna`, not `target/release/kanna`, which is on the volume.
- **Unset, nothing changes:** `target/` is a folder in each checkout.
- **Linked before anything builds.** `kanna_targets` links every folder cargo can make, whether or not it's there yet: each profile's (`debug`, `release`, and any `[profile.NAME]` in `Cargo.toml`), each triple `rustup` has installed (the iOS ones too), `tmp`, `doc`, `package` and `nextest`, and the scripts' own `kanna-build`, `signed`, `kanna-version`, `ios` and `release-ios`. A task's setup (`tasks.setup`, `scripts/setup.sh`) runs it when the worktree is made, so an agent's first plain `cargo build` or `cargo test` writes to the volume through the links. Setting cargo's target dir where plain cargo picks it up isn't possible here: `CARGO_TARGET_DIR` is only in a script's environment, `build.target-dir` would go in the tracked `.cargo/config.toml`, which can't name this Mac's volume, and its `include` of an untracked file is still unstable.
- **Set by `kanna_targets`** in `scripts/env.sh`, which `build.sh`, each `build-*.sh` (`build-ios-ffi.sh` too) and `kanna_version` run first. Each key comes from the main checkout's `build.local.json` (for every worktree), else the building checkout's `build.json`, read with `plutil`. `targets` is only ever local: the drive belongs to this Mac, not the repo, and it says what teardown and eviction may delete, so a `targets` in `build.json` is ignored, and so is a `build.local.json` that's committed. It isn't in Kanna's settings (`~/.kanna-v4/config.json`), which are for Kanna building any project; only this repo's scripts read it.
- **A missing volume falls back to the internal disk,** in the main checkout too ([§5](#5-without-the-volume)). When the root is under `/Volumes/NAME` and `NAME` isn't mounted (absent, or an empty folder left on the internal disk), the build says so, removes the links that point at the missing volume, and builds in real folders. It builds from scratch there: `release/`, SwiftPM's packages and Ghostty (about 5 minutes, into the main checkout's `target/_shared`). The volume is almost always attached, so that's rare, and keeping a mirror of the build on the internal disk isn't worth its space or its sync on every build. `scripts/release.sh` builds the same way: through the links with the volume, from scratch without it. A root that isn't an absolute path falls back the same way.
- **The next build with the volume moves them there.** A real folder moves over (`mv` to `DEST.moving`, rename, link), keeping what it built. If the volume still has an older copy from before it was unplugged, the moved one replaces it. A link to another root moves the same way.
- **A worktree builds one Rust profile,** `debug/`, with its dependencies from a shared compile cache, and folders on the volume are evicted when it runs low ([build store](build-store.md)).
- **Everything reads it through the links:** cargo, SwiftPM (its `workspace-state.json` paths and module cache keep the worktree's `target/` path) and Zig's `--cache-dir`s. `e2e-kanna.sh` stops an app by the state folder it's tied to, not by its path ([e2e cleanup](e2e-cleanup.md)). `.gitignore` ignores `/target` as well as `target/`, since git doesn't count a symlink as a folder.

## 3. Removing a task

`git worktree remove` removes `target/` and the links in it, not the folder on the volume they point to, so Done's teardown removes that folder. The repo's `.kanna/config.json` sets `tasks.teardown` to `scripts/teardown.sh` ([task scripts](task-scripts.md#3-teardown-and-cleanup)), which runs on every Done, also when the worktree is kept: the folder and the worktree's `target/` (its app included) are caches, and the next build makes them again.

```mermaid
flowchart TD
    A["target/ in the worktree"] -->|none| K["nothing to do"]
    A -->|"a folder or a link"| B{"targets set?"}
    B -->|no| K2["leave it: git worktree remove takes a folder"]
    B -->|yes| C{"a link to anything but<br/>ROOT/REPO/WORKTREE?"}
    C -->|"yes: another worktree's, _main, elsewhere"| K2
    C -->|no| M{"its volume mounted?"}
    M -->|no| K2
    M -->|yes| D["rm -rf ROOT/REPO/WORKTREE (a folder, not a link)"]
    D --> E["rm -rf target/ (a folder: the app, the links)<br/>or rm the link (the old layout)"]
```

- **Never the store:** `target/ghosttykit` and `target/ghostty-vt/TRIPLE` are links into `ROOT/_shared`, and `rm -rf` removes links, not what they point to. Unused store entries are pruned by [eviction](build-store.md#5-eviction).
- **Only the worktree's own folder:** on the volume it removes only `ROOT/REPO/WORKTREE` as `kanna_targets` makes it (`ROOT` from `targets` in `build.local.json`, `REPO` the main checkout's folder name, `WORKTREE` this worktree's), and only when that path is a folder, not a link. A `target/` that's a link must read exactly that path (the old layout, from before [running off the volume](build-store.md#6-running-off-the-volume)). It never follows anything else, and never touches the main checkout, `_main/` or another worktree's folder.
- **Nothing to remove exits 0:** no `target/`, `targets` unset, its volume unmounted (it leaves `target/` too, so the folder on the volume keeps the links that lead to it), a link anywhere else, a folder already gone (then it removes `target/`). A failed teardown keeps the task from being Done, so only a failed `rm` exits non-zero.
- **The tracked `.kanna/config.json`** carries it to every clone. It runs main's copy, `"$KANNA_REPO/scripts/teardown.sh"`, so a worktree made before the script existed is torn down too. `.gitignore` ignores the rest of `.kanna/`; your `planning.agent` lives in your own `~/.kanna-v4/config.json`.
- **Tested** by `scripts/test-teardown.sh`, against a fake `ROOT` and `KANNA_AGENTS_HOME`.
- **`apps/kanna/.build`** goes too: teardown removes it, a link or a folder.

## 4. What stays on the Mac

With `targets` set, what a build leaves on the internal disk is what has to survive the volume dropping out, and files too small to matter:

| Stays | Why | Size |
|---|---|---|
| `target/` itself | it holds the links, so `target/NAME` keeps one path | a folder |
| `target/*.app` | what runs: the app, daemon, keeper and `kanna` run from it, and the drive dropping out mustn't take an instance with it ([build store](build-store.md#6-running-off-the-volume)) | about 180 MB per checkout that built it |
| `target/e2e-*/` | an e2e instance's output: a write to a volume that dropped out fails, and a Rust `eprintln!` that fails panics | a few MB |
| `target/ghosttykit`, `target/ghostty-vt/TRIPLE` | links into `ROOT/_shared` | links |
| `CACHEDIR.TAG`, `.rustc_info.json`, `.used` | cargo's and the build's markers | a few KB |
| the main checkout's `target/_shared` | the store while the volume is away ([§5](#5-without-the-volume)) | until it's back |

Everything else is on the volume. What got past that on 2026-12-03, and what stops it now:

| On the Mac | How it got there | Now |
|---|---|---|
| `debug/` and `tmp/` in worktrees no script had built | a plain `cargo build` or `cargo test` before any script made the links: cargo made `target/` itself | setup links them when the worktree is made |
| `aarch64-apple-ios/`, `aarch64-apple-ios-sim/`, `ios/`, `release/`, `kanna-version/` | `build-ios-ffi.sh` and `ios-version.sh` (Xcode's build phase) never ran `kanna_targets`, and it only linked a name once it was there | both run it, and it links every installed triple and the scripts' folders before they exist |
| `debug/`, `kanna-build/`, `signed/` and a store in the main checkout's `target/_shared` (3.4 GB) | builds on 2026-12-01 around 08:00 found the volume unmounted, and fell back; only that checkout's next build would have moved them | the mount job moves them back ([§5](#5-without-the-volume)) |
| `apps/kanna/.build`, 15 GB in 16 checkouts | a plain `swift build` or `swift test`, which uses SwiftPM's default folder, not the scripts' `target/kanna-build` | a link to `ROOT/REPO/WORKTREE/swiftpm`, made with the others; its own folder, since sharing `kanna-build` would give SwiftPM's module cache two paths |
| everything of worktrees whose task had ended | Done's teardown left `apps/kanna/.build`, and all of it when the volume was away; Kanna keeps a worktree with changes | `targets.sh sweep` ([§6](#6-report-move-and-sweep)) |

A worktree's sources (and an ended task's worktree, which Kanna keeps when it has changes or isn't merged) aren't builds, so none of this removes them.

## 5. Without the volume

Unplugged, a build goes on: on the internal disk, saying so (`The volume VHS isn't mounted: building in target/ on this disk until it is`), and what it makes goes back to the volume once it's mounted. The MacBook Pro builds away from the drive; refusing would stop every task until it's plugged in.

- **Builds fall back as before:** `kanna_targets` removes the links that point at the missing volume and builds in real folders; Ghostty and the dependencies' seed build into the main checkout's `target/_shared`.
- **A plain `cargo` in a worktree whose links dangle fails** (`File exists`): its links still point at the volume. Any build script, or `scripts/setup.sh`, drops them first.
- **Mounted again, everything goes back,** not only the checkout that builds next: `scripts/targets.sh mount-job install` adds a launchd agent (`~/Library/LaunchAgents/build.kanna.targets.HASH.plist`, `StartOnMount`) that runs `scripts/targets.sh move` whenever a volume is mounted, logging to `~/Library/Logs/kanna-targets-move.log`. It moves every checkout's stray folders to `ROOT/REPO/WORKTREE/NAME` and links them, and the main checkout's store entries to `ROOT/_shared` (or drops them where the volume has the same key), relinking each checkout's links to them. A build can't do this for other checkouts: an agent's build runs in a sandbox that writes only to its own worktree. The checkout that builds next still moves its own, as before.
- **Only on a Mac with `targets` set:** `mount-job install` refuses without it, and every script does what it did before. The Studio has none.

## 6. Report, move and sweep

`scripts/targets.sh` runs on the repo of the folder it's run in, over every checkout `git worktree list` names:

| Command | Does |
|---|---|
| `report` | each checkout's size on this disk (sources included), its `target/` on this disk, what of it is stray (belongs on the volume, by name), and whether its task is live (on the Desk, the Shelf or merging, from `kanna task list --json`), ended, or isn't a task's |
| `move [--dry-run]` | moves the stray folders and the main checkout's `target/_shared` to the volume ([§5](#5-without-the-volume)); leaves ended tasks' to `sweep` |
| `sweep [--dry-run]` | removes ended tasks' build output, as teardown does: their `target/` and `apps/kanna/.build`, and `ROOT/REPO/WORKTREE`; with the volume away, the folders in `target/` but not its links. Then the main checkout's `target/_shared/sccache` (the compile cache of builds without the volume). Then `move` |
| `mount-job install\|remove\|show` | the launchd agent of [§5](#5-without-the-volume) |

- **Never under a build:** a checkout with a build running (a cargo, rustc, swift, xcodebuild, zig, clang or ld whose folder is in it, or a process naming its `target/` other than its app and e2e output) is left, and said so. When `ps` can't list processes (in an agent's sandbox), `move` and `sweep` do nothing, and `--dry-run` says its list doesn't leave those out.
- **Only inside the checkout:** `target/` and `apps/kanna/.build` count only when their parent folder is the checkout's own (not reached through a link), and a `target/` that's a link is never emptied: a link is removed or left, never followed.
- **Ended is only what Kanna says:** a worktree named `task-XXXXXXXX` (or `task-XXXXXXXX-…`, a run's or the queue's) whose task isn't in `kanna task list --json`. When `kanna` doesn't answer, `sweep` removes no task's output. The main checkout, `merge-queue` and `.worktrees/*` are never a task's.
- **One at a time:** `move` and `sweep` hold `ROOT/_shared/.move.lock`.
- **Tested** by `scripts/test-targets.sh` (about 7s): a scratch targets root on a disk image (a folder, with a missing `/Volumes/NAME` standing in while unplugged, when `hdiutil` can't attach), a fake repo with a crate, and three worktrees. Setup links; a plain `cargo build`, `cargo test`, a custom profile, `--target aarch64-apple-ios` and a `kanna-version` build leave no folder on the disk; with the volume detached a worktree builds on the disk, `sweep` removes an ended task's folders but not its links, nor anything a `target/` link leads to outside the worktree, and `move` moves nothing; attached again, `move --dry-run` lists and changes nothing, `move` leaves a busy worktree, moves the rest and the store entry and relinks it; `sweep --dry-run` names only the ended task, `sweep` removes it and keeps live ones, and removes nothing when `kanna` doesn't answer; an `apps/kanna/.build` that links anywhere but the targets root is left as it is. It needs `ps`, so it skips in an agent's sandbox.
