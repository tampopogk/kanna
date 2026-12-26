# Kanna's merge pipeline

Status: built. Tested by the merge queue running on this repo. Uses the [default merge-queue pipeline](merge-queue-pipeline.md) in the [merge queue](merge-queue.md); builds on the [build store](build-store.md).

This repo, kanna-v4, has its own [`.kanna/pipelines/merge-queue.kojo`](../../.kanna/pipelines/merge-queue.kojo), a copy of the [default pipeline](merge-queue-pipeline.md) whose test stage names the script itself, so the repo sets no `merge.test`:

```
merge   = run git merge --no-ff -m "$KANNA_MERGE_MESSAGE" "$KANNA_MERGE_HEAD" label "merging"
resolve = agent prompt merge-resolve verdict label "resolving conflicts"
test    = run scripts/merge-test.sh label "testing"
judge   = agent prompt merge-judge verdict label "judging a failure"
merge   -[pass]-> test
merge   -[fail]-> resolve
resolve -[pass]-> test
test    -[pass]-> done
test    -[fail]-> judge
judge   -[pass]-> done
```

The resolver and the judge are `tasks.agent`, with Kanna's `merge-resolve` and `merge-judge` prompts. `kanna pipeline check merge-queue` checks the file. The rest of this spec is what the script does, and why the queue's build stays warm.

The file needs a daemon that knows `agent` and `label` ([Kojo §2](kojo.md#2-stages), [§3](kojo.md#3-attributes)): one older than them refuses it, and every entry fails, until the Kanna that runs this repo's queue has them.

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
