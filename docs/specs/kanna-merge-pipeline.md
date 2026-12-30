# Kanna's merge pipeline

Status: built. Tested by the merge queue running on this repo. Uses the [default merge-queue pipeline](merge-queue-pipeline.md) in the [merge queue](merge-queue.md); builds on the [build store](build-store.md).

This repo, kanna-v4, has its own [`.kanna/pipelines/merge-queue.kojo`](../../.kanna/pipelines/merge-queue.kojo), a copy of the [default pipeline](merge-queue-pipeline.md) whose test stage names the script itself, so the repo sets no `merge.test`, and whose `lands` line gives the project one queue, on jeremys-mac-studio ([Where it runs](#where-it-runs)):

```
lands   = on jeremys-mac-studio
batch   = 8
merge   = run git merge --no-ff -m "$KANNA_MERGE_MESSAGE" "$KANNA_MERGE_HEAD" each entry label "merging"
resolve = agent prompt merge-resolve verdict each entry label "resolving conflicts"
test    = run scripts/merge-test.sh label "testing"
judge   = agent prompt merge-judge verdict label "judging a failure"
settle  = settle by halves label "narrowing"
merge   -[pass]-> test
merge   -[fail]-> resolve
resolve -[pass]-> test
test    -[pass]-> settle
test    -[fail]-> judge
judge   -> settle
settle  -[fail, max 5]-> merge
settle  -> done
```

The resolver and the judge are `tasks.agent`, with Kanna's `merge-resolve` and `merge-judge` prompts. `kanna pipeline check merge-queue` checks the file. The rest of this spec is what the script does, and why the queue's build stays warm.

The file needs a daemon that knows `agent` and `label` ([Kojo §2](kojo.md#2-stages), [§3](kojo.md#3-attributes)): one older than them refuses it, and every entry fails, until the Kanna that runs this repo's queue has them. The same goes for `lands`, which 4.2.6-staging.1 is the first release to read: on a machine with an older Kanna, every merge of this repo fails.

## Where it runs

With [one queue per project](merge-queue-machines.md), the file's `lands` line says which machine. Chosen by the user, 28 Dec 2026; in the file since 29 Dec, once both machines had 4.2.6-staging.1:

- **The Studio merges, tests and lands:** it's always on, and the MacBook Pro travels. It lands each entry by pushing to origin's main ([merging to origin's main](merge-queue-origin.md)), so it is signed in to GitHub as its terminals are. Tasks on the MacBook Pro join its queue over the link.
- **No stage is placed elsewhere:** the test runs on the Studio, away from the MacBook Pro's task builds (26m 38s on 2026-12-03 against the usual 5, and four file-event tests timed out there). A Linux run on r720-1 would be `on r720-1, here within 2h` on the test stage, once the suite has passed there by hand ([merge queue across machines §4](merge-queue-machines.md#4-stages-on-other-machines)).
- **The Studio's main checkout doesn't matter to a landing:** the queue merges in its own worktree and pushes to origin, so uncommitted changes there, or being behind origin, hold nothing up. A checkout with uncommitted changes isn't fast-forwarded, so it stays behind until they're committed or dropped.
- **A failed test's whole log stays on the Studio.** The task's agent on the MacBook Pro gets the failures in its message; `kanna --host jeremys-mac-studio queue log QUEUE` prints the rest.
- **The MacBook Pro hears of a landing by fetching.** Its own queue no longer runs, so its daemon fetches origin's main when one of its tasks lands on the Studio, and when a task starts ([merge queue across machines §8](merge-queue-machines.md#8-what-merging-to-origins-main-already-does)). Nobody has to run `git fetch origin` there after a landing.

### Backing out

If merges stop working, the queue can't land the revert, so it goes to origin by hand. It takes someone who can push to this repo's main: the user, or an agent the user tells to.

1. **Push the revert,** from a clone on either machine, in a worktree of its own so no checkout changes:

   ```sh
   git fetch origin
   git worktree add --detach .worktrees/lands-revert origin/main
   cd .worktrees/lands-revert
   sed -i '' '/^lands /d' .kanna/pipelines/merge-queue.kojo
   git commit -am "Merge queue: each machine merges its own tasks again"
   git push origin HEAD:main
   ```

2. **Run `git fetch origin` in the main checkout of both machines.** A daemon reads `lands` from origin's main as its clone last heard it, at each merge, so nothing needs a restart. A machine that is off can be fetched later.
3. **Take out each task that waits to join or hangs on the Studio,** on the task's own machine: `kanna task merge --cancel TASK`, then `kanna task merge TASK -m SUMMARY` again, which goes into that machine's own queue. An entry already on the Studio isn't moved by the revert: it lands there unless it's taken out. While the Studio is offline, only an entry that hasn't joined comes back at once; one that has joined is taken out when the Studio is back.

## 1. The test script

```mermaid
flowchart LR
    subgraph R["repo"]
        Q[".kanna-worktrees/merge-queue<br/>(every entry)"]
    end
    subgraph V["targets (ROOT)"]
        F["kanna/merge-queue/<br/>debug/ (warm)"]
        S["_shared/cargo (seed), sccache, ghostty-vt"]
    end
    Q -->|"target (link), by merge-test.sh"| F
    S -->|"seed clone, the first time"| F
```

The test stage, `scripts/merge-test.sh`, sets up the build the way `build.sh` does: it links `target/` to `ROOT/kanna/merge-queue` on the build volume, links libghostty-vt from the store, starts from main's dependency seed the first time, and uses the compile cache ([build store](build-store.md)). Then it runs every test with cargo-nextest (`cargo nextest run --workspace --no-fail-fast`, each test its own process, ten at a time; the pinned version comes from the build store), and the doctests with `cargo test --doc` ([fast builds §3](fast-builds.md#3-built)). With arguments it passes them to nextest and skips the doctests: `scripts/merge-test.sh -p kanna-daemon NAME`.

The daemon knows nothing of this. It only keeps the queue's worktree at the same path for every entry ([merge queue §3.1](merge-queue.md#31-the-queues-worktree)), so cargo's fingerprints stay valid and a run rebuilds only the crates the merge changed.

## 2. One build folder

One build folder is safe here, though a `CARGO_TARGET_DIR` shared by task worktrees isn't ([build store §7](build-store.md#7-rejected)), because the queue runs one entry at a time and nothing else builds in its worktree. The queue's build is warm for main as it last landed, which is the closest starting point for the next merge.

The build folder can be [evicted](build-store.md#5-eviction) like any other when the volume runs low, except while a run is using it, and the next run starts it from the seed again.

## 3. Timings

The queue's first build from the seed took 6m08s for 28 crates, and a build after a change to `kanna-daemon` took 12s for one crate.

## 4. Tests

The e2e scenario `merge_queue` checks with a mock repo that across every entry the queue's worktree found `target/` cold only once ([merge queue §8](merge-queue.md#8-tests)).
