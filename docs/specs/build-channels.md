# Build Channels

**Status:** built · **Builds on:** [instances](instances.md) · **Why:** Kanna is developed inside Kanna: every task builds and runs its own Kanna in its worktree while the Kanna it works in keeps running

A build of Kanna is one of three **channels**, chosen when it's built. Each channel is a separate app (its own name, bundle ID and folders), so all three run side by side; a **dev** build made in a git worktree is, in addition, an app of its own named after the worktree, so every task's Kanna runs beside the others and beside the one it was built from.

Channels and instances are for developing and testing Kanna, not a user feature: the app offers no way to start an instance, and users get one Kanna and work on another project in a Desk (File → New Desk, `kanna PATH`). Developers reach instances through dev builds, the e2e scripts and `kanna --instance`.

## 1. What each build is

| Build | App name | Bundle ID | Default instance | Its folder | CLI starts it with |
|---|---|---|---|---|---|
| `scripts/build.sh production` | Kanna | `dev.kanna.app` | `default` | `kanna-prod` | `open -b dev.kanna.app` (installed in /Applications) |
| `scripts/build.sh staging` | Kanna Staging | `dev.kanna.app.staging` | `default` | `kanna-staging` | `open -b dev.kanna.app.staging` |
| `scripts/build.sh` in the main checkout | Kanna Dev | `dev.kanna.app.dev` | `default` | `kanna-dev` | `open -a <checkout>/target/Kanna.app` |
| `scripts/build.sh` in `.kanna-worktrees/task-3f9a1c2e` | Kanna Dev task-3f9a1c2e | `dev.kanna.app.dev.task-3f9a1c2e` | `task-3f9a1c2e` | `kanna-dev-task-3f9a1c2e` | `open -a <worktree>/target/Kanna.app` |

The iPhone app has the same three channels as three apps, *Kanna*, *Kanna Staging* and *Kanna Dev* ([iPhone release §1](ios-release.md#1-decisions)).

The dev build in the main checkout is the Kanna that came before channels: same bundle ID, same `kanna-dev` folder, same terminals and layout.

What each one is for (decided with the user, 2026-11-08):

| Build | For |
|---|---|
| Kanna (production) | users: the release on kanna.build |
| Kanna Staging | the Kanna the user works in, on every machine of theirs (the MacBook Pro's app, the Studio's served daemon): Developer ID signed and notarized, so macOS keeps its Keychain and privacy grants across updates, and updated by Sparkle from each staging release |
| Kanna Dev (the main checkout) | trying a change on main before it ships: `scripts/build.sh dev`. It's ad-hoc signed, so every rebuild is a new app to macOS and asks again for the Keychain and privacy prompts |
| Kanna Dev task-… (a worktree) | a task trying its own change |

So a change reaches the user's Kanna by a staging release (`scripts/release.sh --staging`, [release](release.md#the-staging-channel)), not by rebuilding the dev app. Each staging release is a candidate that soaks there before the same commit is promoted to production ([release candidates](release-candidates.md)). A Kanna's work moves from one folder to another, its Shelf and its machine key included, live, its terminals and agents running on, with `scripts/move-instance.sh` ([instance move](instance-move.md)).

```text
~/Library/Application Support/
├── kanna-prod/                  production's default instance
├── kanna-prod-work/             production's instance named work
├── kanna-staging/               staging's
├── kanna-dev/                   the main checkout's dev build
├── kanna-dev-task-3f9a1c2e/     the dev build of worktree task-3f9a1c2e
│   └── instance.json            {channel, name, bundle, checkout, worktree, version, app, daemon}: which Kanna it belongs to (§4)
└── kanna-dev-task-7c01d4aa/     another worktree's
```

Each folder is a whole Kanna (daemon, keeper, terminals, layout, Shelf), so nothing is shared between them. Instance names are per channel: `--instance work` in a staging build is `kanna-staging-work`.

## 2. How a build knows what it is

```mermaid
flowchart LR
    S["scripts/build.sh [channel]"] -->|"KANNA_CHANNEL"| B["crates/kanna-build<br/>build.rs: channel; checkout;<br/>worktree when .git is a file"]
    B --> CLI["kanna<br/>default instance, app to start"]
    B --> D["kanna-daemon<br/>default socket, instance.json"]
    B -->|"target/release/kanna-build<br/>prints the identity"| P["build-kanna-app.sh<br/>Info.plist: CFBundleName,<br/>CFBundleIdentifier, KannaChannel,<br/>KannaInstance"]
    P --> A["Kanna.app<br/>default socket, Dock badge"]
```

- **One source of truth:** `crates/kanna-build` derives everything from the channel and the worktree's folder name (kept to letters, digits, `-` and `_`, 32 at most; the bundle ID lowercases it). `KANNA_CHANNEL` defaults to `dev`; a plain `cargo build` in a worktree makes that worktree's dev CLI.
- **Crates carry no version:** no `Cargo.toml` has a `version` field, so Cargo takes them as `0.0.0` and won't publish them, and nothing reads `CARGO_PKG_VERSION`. Kanna's version comes from the git tag through `crates/kanna-build`. A made-up `0.1.0` in the build output read like Kanna's version, and following the release version would rebuild every crate on each release.
- **The app** reads `KannaChannel`, `KannaInstance`, `KannaCommit` and `KannaVersion` from its Info.plist; staging and dev builds put a STAGING or DEV band on their Dock icon, the Kanna menu's About and Quit items are named after the app, and the About panel reads `Version VERSION (COMMIT)` in production and `Version VERSION (CHANNEL COMMIT)` otherwise, `VERSION` in full, so a staging release shows `X.Y.Z-staging.N`.

## 3. Which Kanna a command reaches

```mermaid
flowchart TB
    Q{"--instance NAME?"} -->|yes| N["NAME in this build's channel"]
    Q -->|no| S{"$KANNA_SOCKET?"}
    S -->|"yes (any Kanna terminal)"| T["that terminal's Kanna, whatever its channel"]
    S -->|no| I{"$KANNA_INSTANCE?"}
    I -->|yes| N2["that name in this build's channel"]
    I -->|no| W["this build's default instance<br/>(the worktree's, in a worktree)"]
```

So in production's terminals every `kanna` talks to production; to open or reach the worktree's own Kanna from there, use `scripts/run-kanna.sh`, which clears `KANNA_SOCKET`, `KANNA_STATE_DIR`, `KANNA_INSTANCE` and `KANNA_TERMINAL` for the app it opens as for the CLI. A build started with another Kanna's socket or folder anyway refuses it (§4).

Which `kanna` binary a shell runs (`KANNA_CLI` in a Kanna terminal, the global link `~/.local/bin/kanna` elsewhere): [which kanna a shell runs](cli-per-instance.md).

## 4. A folder belongs to one Kanna

An instance folder belongs to the Kanna its `instance.json` names, by bundle ID: the channel, and for a dev build in a worktree, the worktree (`dev.kanna.app.dev.task-3f9a1c2e`). No other build opens it, serves it or replaces its daemon or keeper, whatever `KANNA_SOCKET` and `KANNA_STATE_DIR` say; only a build of the same Kanna takes over, and only one at least as new, as an update does.

| Who | Refuses | Says |
|---|---|---|
| The app, at launch | a state folder or socket folder whose `instance.json` names another bundle: it exits 1 before it reads or starts anything, with an alert unless it runs in the background | `FOLDER belongs to Kanna Staging (/Applications/Kanna Staging.app), and Kanna Dev task-3f9a1c2e doesn't open, serve or replace another Kanna's daemon or keeper: unset KANNA_SOCKET and KANNA_STATE_DIR, or start it with scripts/run-kanna.sh` |
| The daemon, at start | the same, before it takes the folder's lock or writes `instance.json` (which it writes, with its `version`, only for its own folder) | the same line, in the log, exit 1 |
| The daemon, at an app's hello | an app of another build that names another bundle, or none (`other_kanna`), or is the same Kanna at an older version (`older_build`). It replies, logs the refusal once per app, and runs on; it stops for the app, as before, only when the app is the same Kanna at the same or a newer version | `this is Kanna Staging's daemon, and the app is Kanna Dev task-5b95ee09: another Kanna doesn't use or replace it` |
| The app, refused so | it stops reconnecting and quits with the daemon's reason, rather than retrying until no app is attached | |
| The keeper, at an upgrade | a binary of another bundle than its folder's `instance.json`, or one that doesn't say (`--check-upgrade` prints `kanna-keeper: of BUNDLE` after it says it can resume). It keeps its code and its terminals, as for any upgrade that fails | `BINARY is BUNDLE, and this keeper holds the terminals of FOLDER, which belongs to Kanna Staging (…): a keeper becomes only its folder's Kanna` |

So a keeper never swaps between Kannas: its daemon is always its folder's, and the keeper itself takes no other's code. An [instance move](instance-move.md) still carries a keeper to another folder (the move is the one way across), where the receiving Kanna's daemon upgrades it to its own build, which that folder's `instance.json` names. A folder with no `instance.json`, or one with no bundle (written before bundles were), belongs to the first Kanna that starts there.

Versions compare as semver: `4.1.2-staging.3` is older than `4.1.2-staging.10` and than `4.1.2`. Two dev builds of one worktree have the same version, so a rebuild takes over its own Kanna as it always did.

**Why, the incident of 2026-12-02.** On 2026-11-18 08:43 the agent of task-5b95ee09, in a Kanna Staging terminal, ran `scripts/run-kanna.sh` with no command. That ran `open target/Kanna.app` without clearing the terminal's variables, and `open` hands the caller's environment to the app, so the dev app started with Staging's `KANNA_SOCKET` (the CLI form of the script cleared them; the open form didn't). Its next command, `scripts/run-kanna.sh workspace list`, found no dev Kanna on its own socket and started a second copy of the app there, the one the agent used. The first sat on Staging's socket for 14 days, its hello refused as `app_attached` while Staging's app was attached. At 2026-12-02 10:24:00 Staging's app had just been dropped for falling 153 MiB behind; for that moment no app was attached, the old app's hello was the first, and Staging's daemon stopped itself for an app "from another build". Both apps then started their own daemons in turn, and each upgraded the keeper to its build: four swaps in 17 seconds, until Staging's daemon held the folder at 10:24:18. Nothing here was new code: the rule stopping a daemon for any other build's app dated from 2026-10-14, and `run-kanna.sh` had always opened the app so. `run-kanna.sh` now clears `KANNA_SOCKET`, `KANNA_STATE_DIR`, `KANNA_INSTANCE`, `KANNA_TERMINAL`, `KANNA_PANE` and `KANNA_MUX` for both forms, and the table above holds even for a build that is started with them anyway, or for an older build, once the folder's own Kanna has this rule.

Tested by `another_kannas_folder` in `scripts/e2e/lifecycle.sh` (a dev build started with a staging-like folder's socket and state folder in its environment: its app and daemon refuse, an app of another Kanna is refused at hello, its keeper doesn't replace that folder's, and the folder's daemon, keeper and terminal run on), `an_app_of_another_kanna_or_an_older_build_is_refused_and_the_daemon_runs_on` in `crates/kanna-daemon/tests/restart.rs`, `a_keeper_becomes_only_a_build_of_the_kanna_its_folder_belongs_to` in `crates/kanna-keeper/tests/keeper.rs`, and `a_folder_belongs_to_the_kanna_its_record_names` and `versions_order_as_semver` in `crates/kanna-build`.

## 5. Running and cleaning up

| Command | Does |
|---|---|
| `scripts/build.sh [production\|staging\|dev]` | builds everything as that channel (default `dev`); `scripts/build-kanna-app.sh` takes the same argument. Dev builds the Swift app in debug, the others in release; a worktree starts from the main checkout's builds ([build speed](build-speed.md)) |
| `scripts/run-kanna.sh` | opens this checkout's `target/Kanna.app` |
| `scripts/run-kanna.sh COMMAND …` | runs this checkout's CLI against this checkout's Kanna (starting it if needed), from anywhere, a production terminal included |
| `kanna instances` | the running instances of every channel: name, channel, windows and panes, and the worktree a dev build came from (`(gone)` once it's removed) |
| `kanna instances prune` | deletes the folders of instances whose worktree is gone, keeping any that still answer or whose keeper still runs |
| `scripts/move-instance.sh TO [--dry-run] [--serve]` | moves the Kanna this terminal runs in to the instance folder TO, on this Mac: its records, machine key, windows, and keeper with every terminal ([instance move](instance-move.md)) |
| `kanna --version` | the CLI's version and which app it is, e.g. `kanna 4.1.1-dev (Kanna Dev task-3f9a1c2e)` |

Any build can run with `KANNA_DEBUG=1` (the planner's dev Kanna does): it answers `debug.*` and shows **Debug** in its title bars, and is otherwise the same, its clipboard included ([terminal](terminal.md#5-debug-mode)).

Production is the build that goes in /Applications (`ditto target/Kanna.app /Applications/Kanna.app`); its folder starts empty. To carry a Kanna's work to another build (its Shelf, history, schedules and machine key), run `scripts/move-instance.sh TO` in one of its terminals ([instance move](instance-move.md)): the receiving Kanna must be quit, and its terminals closed; the old one's terminals and agents move with its keeper.

## 6. Open questions

- **Pruning on `task done`:** the daemon removes a task's worktree; it could also prune that worktree's dev instance then, rather than waiting for `kanna instances prune`.
- **The older apps' names:** `/Applications/Kanna.app` and `Kanna Staging.app` may still be Kanna v3 (`build.kanna`, `build.kanna.staging`, folder `Kanna`); channels use different bundle IDs and folders, so installing production replaces only the file.
