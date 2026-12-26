# Fast Builds

**Status:** proposed, nothing built · **Builds on:** [build speed](build-speed.md), [build store](build-store.md), [release](release.md) · **Why:** we build constantly, in every task worktree, the merge queue and each release, several at once on a 16 GB Mac

Measured on 20 Dec 2026 (10-core, 16 GB MacBook Pro, other agents building at the same time). Most of the time lost is in four places: our own crates recompile after every commit, the merge queue runs its test binaries one after another, the two shared caches (seed and sccache) are not working, and builds starve each other. The plan fixes those first, in order of gain.

## Contents

1. [Measured](#1-measured)
2. [Causes](#2-causes)
3. [Plan](#3-plan)
4. [Other machines](#4-other-machines)
5. [Releases](#5-releases)
6. [Measured and not worth doing](#6-measured-and-not-worth-doing)
7. [Glossary](#7-glossary)

## 1. Measured

| What | Time | Notes |
|---|---|---|
| Cold workspace, no cache: `cargo build` | 206 s, 1,643 CPU-s | 525 units; rustls 66 s, libsqlite3 50 s, merman-elk-layered and merman-render 35 s each |
| Cold workspace: `cargo test --no-run` after it | 139 s, 922 CPU-s | daemon 44 s + 40 s |
| Fresh worktree, `scripts/build.sh`, seed missing | **408 s** | seed build 279 s, our crates 78 s, Swift 48 s |
| Fresh worktree, seed there | ~127 s | the 408 s less the seed build; 45 s when the Mac was idle ([build store §7](build-store.md#7-measured)) |
| Fresh worktree, then `cargo test --no-run` | 83 s, 503 CPU-s | first passing test 6 s later |
| After a commit, nothing else changed: `cargo test --no-run` | **20 s idle, 83 s busy**, 115 CPU-s | daemon compiled twice, `kanna`, `kanna-net`, keeper |
| `build.sh` after `cargo test`, nothing changed | 25 s | 12 s recompiling the same five crates |
| Edit one daemon file, `cargo test -p kanna-daemon --no-run` | 19–25 s | daemon test build 24 s |
| Merge queue: compile before tests (28 runs) | **46 s to 21 min, median 105 s** | 7–13 crates each time |
| Merge queue: test run (28 runs) | **290–349 s** | 91 binaries, one at a time |
| Four slowest test binaries, one at a time / together | 204 s / **69 s** | all pass both ways |
| Swift app, fresh debug build / no-op / one file | 48 s / 4–6 s / 6 s | 10 s of the 48 is package resolve |
| Phone app, in a release | 67 s | Rust library 27 s, archive 29 s, install 10 s. A dev build wasn't measured |
| Staging release v4.2.2-staging.1, warm | **11 min 5 s** | [§5](#5-releases) |
| sccache, same crates into a second build folder | **0 of 11 hits** | 11 of 11 into the same folder; cache full at 30 GB |
| Build folders on the volume | 407 GB in 57 folders | median 5 GB; merge queue's 53 GB; this task's 9.9 GB after one session |
| Rust and Swift compilers running at once, all agents | 22 processes, 6.8 GB | load average 15–58 on 10 cores during these runs |

Times are wall clock unless marked CPU-s (the sum of every compile unit, from `cargo --timings`), which doesn't move with load.

## 2. Causes

```mermaid
flowchart LR
    G["a commit, a tag,<br/>or KANNA_CHANNEL set"] --> B["kanna-build<br/>bakes commit and version"]
    B --> C["kanna-crash"]
    B --> N["kanna-net"]
    B --> K["kanna-keeper"]
    B --> D["kanna-daemon<br/>54k lines, built twice"]
    B --> CLI["kanna<br/>13 test binaries"]
    N --> D
    N --> CLI
    C --> D
    K --> D
```

- **Identity baked into a base crate.** `kanna-build`'s build script reads HEAD, the branch, every tag and `KANNA_CHANNEL`, so a commit, a release tag made by anyone, or switching between `build.sh` and `cargo test` recompiles five crates in every worktree. The merge queue pays it on every merge.
- **Tests run serially.** `cargo test` runs one binary at a time. The slow ones wait on timeouts, so they take the same time side by side.
- **The seed is deleted after a day.** The store prunes entries nothing links to, and a seed is cloned, never linked. The first fresh worktree after a quiet day rebuilds it (279 s), and a worktree behind main's `Cargo.lock` gets none.
- **sccache misses on every build folder but its own.** With cargo 1.99 and sccache 0.14 the folder's path is part of the key. It adds process overhead to every compile and 30 GB, and returns nothing.
- **Builds starve each other.** Each cargo starts 10 compilers. The same 115 CPU-s took 20 s alone and 83 s beside three others; the queue's worst case was 21 min.
- **Build folders only grow.** Incremental data and old test binaries pile up until eviction removes the whole folder.

## 3. Plan

Biggest gain first. Each step is re-measured against §1 before the next.

| # | Step | Gain | Cost |
|---|---|---|---|
| 1 | **Built: a dev build watches no git state.** Its commit is read from git when asked (`kanna_build::commit()`); its version stays compiled in and is refreshed by `build.sh` and `merge-test.sh` only when a new `vX.Y.Z` tag changes it ([versions](release.md#versions)). `build.sh` no longer exports `KANNA_CHANNEL=dev` to cargo. A build with `KANNA_VERSION`, `KANNA_COMMIT` or another channel compiles both in as before. | measured: after a commit, `cargo test --no-run` 20 s → **1.0 s**, 0 crates; `build.sh` after `cargo test` 25 s → 12–17 s, 0 crates; back to tests 22 s → 1.3 s | a dev build's commit is the checkout's HEAD when the process first asks, and `unknown` away from its checkout; a plain `cargo build` keeps the old `X.Y.Z-dev` after a release tag until `build.sh` runs. Release builds unchanged (`scripts/test-release.sh` passes) |
| 2 | **Built: cargo-nextest for the queue and `check.sh`.** `merge-test.sh` runs `cargo nextest run` (0.9.154, pinned and checksummed in `scripts/env.sh`, kept in the store), then `cargo test --doc`. `check.sh` reads its failures. | measured, this Mac busy (load 13–70): the test run 290–349 s → **103–109 s**, 1,277 tests pass; 189 s at five at a time; doctests 3 s | tests run ten at a time, so one that shares a port or folder with another would now fail (none did in three runs); the test log reads `PASS [0.01s] crate::binary name`, with a failing test's output at the end |
| 3 | **Built: seeds that stay.** Prune keeps the newest seed of each family for 30 days; the merge queue builds the seed for a batch's `Cargo.lock` when the store has none; `tasks.setup` (`scripts/setup.sh`) links a new worktree's build folder, clones the seed into it and links libghostty-vt before the agent starts, so a plain `cargo` starts warm. | measured, load 35–65: setup 2–4 s; first passing test (`cargo test -p kanna-layout`) **7 s**; `cargo test --workspace --no-run` 127 s with 0 dependencies compiled (373 without the seed); `build.sh` after it 99 s. Was 408 s with the seed pruned | 1.7 GB per kept seed; the queue's batch that changes `Cargo.lock` waits for the seed build (9 min at load 60–70); setup never builds, so with no seed in the store a worktree starts cold as before |
| 4 | **Built, the stopgap: `build.jobs = 5`** in `.cargo/config.toml`, so one cargo runs at most 5 compilers on this Mac's 4 fast and 6 slow cores. `release.sh` keeps all cores (`CARGO_BUILD_JOBS`). **Not built: one limit across every cargo.** A jobserver FIFO shared by all builds loses a token whenever a compiler holding one is killed, and nothing can tell; it needs a process that owns the tokens and takes them back when a holder dies. | measured: rebuilding all our crates' tests, 41 s at 10 jobs and 36 s at 5 (load 8); five crates, 25–26 s at 10 and 27–29 s at 5. Three agents now start at most 15 compilers, not 30 | a cold build of the dependencies alone on an idle Mac is slower (not measured); several agents still add up |
| 5 | **Built: sccache off.** `KANNA_SCCACHE` defaults to 0 ([compile cache](build-store.md#4-the-compile-cache)). Why the build folder's path reaches its key isn't found. | cold builds stop paying for misses; the 30 GB cache is still on the volume, for the user to delete | dependencies that differ from the seed compile locally, as they did in effect |
| 6 | **Built: build folders trimmed** by `build.sh` and `merge-test.sh` before they compile (`kanna_trim_build`). Every rebuild leaves a new set of per-unit object files in `deps/` and cargo never deletes the old set: the queue's folder held 535,653 of them, 532,433 more than two days old. The trim keeps each crate's newest set, and drops incremental folders no build has used for 7 days. | the queue's folder: 57 GB, of which the object files and their incremental copies are most; measured after it lands. This task's folder: 108,130 files gone in 22 s, and nothing recompiles after | the first trim of a big folder takes about 20 s; a crate not built for 7 days compiles in full once when next edited |
| 7 | **SwiftPM packages from the store.** Resolution state becomes a store entry keyed by `Package.resolved`. | 10 s per fresh worktree | small; main's checkout no longer has to be built |
| 8 | **Split `kanna-daemon`.** Its 54k lines become several crates. | an edit rebuilds one part: 19–25 s → an estimated 5–10 s | weeks of conflicts with every running task; proposed only after 1–4 are measured |

## 4. Other machines

Test shards on the Studio (arm64), the iMac `jeremys-imac` (x86_64, reached through the relay) and the R720 (Linux) ([merge queue batches](merge-queue-batches.md)) start warm without a shared compile cache:

- **Same platform, no compile.** The queue builds the batch's tests once and packs them with `cargo nextest archive`; a shard on another arm64 Mac runs the archive (`cargo nextest run --archive-file`), with the checkout only for fixtures.
- **Another platform compiles once.** The R720 and the iMac each keep one checkout and build folder per repo, started from their own seed, and build their own archive for the batch: step 1 makes that our changed crates only. An arm64 archive doesn't run on the iMac, and nothing built on it is shared with the arm64 Macs.
- **Not measured: the iMac's build time.** Its shard is worth having only if compiling our changed crates there and running its tests beats the Mac-only tests' turn on the Studio; time it before the queue counts on it.
- **Each machine has its own store,** keyed as today (rustc version, triple, profile, `Cargo.lock`), built by its first job after a lock change.
- **Rejected for now: sccache on shared storage.** It needs hits across folders and paths first (§1: 0 of 11).

## 5. Releases

The last staging release, from a warm release worktree:

| Phase | Time |
|---|---|
| arm64: build / dSYMs and strip / sign / DMG, notarize, staple | 72 s / 29 s / 5 s / 53 s |
| x86_64: build / dSYMs and strip / sign / DMG, notarize, staple | 64 s / 30 s / 6 s / 70 s |
| Linux tarball | 102 s |
| Feeds and notes | 25 s |
| Tag, GitHub upload, publish feeds | 140 s |
| Phone app: build, archive, install | 67 s |

- **Overlap the waits** (proposed): notarize arm64 while x86_64 builds, and build the Linux tarball beside both. About 2–3 min of 11, and every artifact is byte-for-byte what it is today. Cost: interleaved output, and three builds at once on this Mac.
- **arm64-only candidates** (the user's call): saves 170 s (26%). It changes what a staging release contains: no x86_64 DMG or feed until promote, so the Intel build is first made at promotion. Not done unless asked.
- **Signing and notarization stay as they are.**

## 6. Measured and not worth doing

| Change to the `dev` profile | Rebuild all our crates' tests | One daemon edit | `protocol_cases` runs in |
|---|---|---|---|
| as it is (`opt-level = 1`, line tables) | 37 s | 19 s | 6.6 s |
| `opt-level = 0` | 38 s | 27 s | 10.5 s |
| no debug info | 41 s | (noisy) | 6.5 s |
| `CARGO_INCREMENTAL=0` | 66 s | 93 s | 7.2 s |

- **A shared target folder** stays rejected ([build store §8](build-store.md#8-rejected)).
- **Slimming dependencies:** the seed already takes them off every build but the seed's own.

## 7. Glossary

| Term | Meaning |
|---|---|
| **CPU-s** | compile time summed over every unit, whatever ran beside it |
| **Seed** | the store's build of main's Rust dependencies, cloned into a fresh worktree |
| **Jobserver** | the token pool cargo and rustc share to limit parallel jobs; one can span many cargo runs |
| **nextest** | a test runner that runs each test as its own process, binaries in parallel, and can pack built tests into an archive |
