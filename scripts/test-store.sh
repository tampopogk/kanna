#!/usr/bin/env bash
set -uo pipefail

scripts="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
dir="$(mktemp -d "${TMPDIR:-/tmp}/kanna-store.XXXXXX")" && dir="$(cd "$dir" && pwd -P)" || exit 1
pids=()
trap 'for p in ${pids[@]+"${pids[@]}"}; do kill "$p" 2>/dev/null; done; chmod -R u+w "$dir"; rm -rf "$dir"' EXIT
failed=0
fail() { echo "FAIL: $*"; failed=1; }

export KANNA_LOCK_POLL=0.1
main="$dir/repo"
git init -q -b main "$main" && git -C "$main" -c user.email=e@e -c user.name=e commit -q --allow-empty -m first || exit 1
config() { printf '{"targets": "%s"%s}\n' "$1" "${2:+, \"free\": $2}" >"$main/build.local.json"; }
root="$dir/volume/kanna-targets"
config "$root"
worktree() { git -C "$main" worktree add -q "$main/.kanna-worktrees/$1" -b "$1" >/dev/null 2>&1 && echo "$main/.kanna-worktrees/$1"; }

. "$scripts/env.sh"
. "$scripts/store.sh"

slow() { sleep 1; echo built >>"$dir/count"; mkdir "$1" && echo "$2" >"$1/out"; }
broken() { mkdir "$1" && echo half >"$1/out"; return 1; }
store="$root/_shared"
wt="$(worktree task-a)"

entry="$(kanna_store "$wt" thing k1 slow one 2>/dev/null)" || fail "publish: exit $?"
[[ "$entry" == "$store/thing/k1" && "$(cat "$entry/out")" == one ]] || fail "publish: got $entry"
[[ ! -w "$entry" && ! -w "$entry/out" ]] || fail "publish: the entry is writable"
[[ -z "$(ls -d "$store/thing/"*.tmp-* "$store/thing/"*.lock 2>/dev/null)" ]] || fail "publish: left $(ls "$store/thing")"

rm -f "$dir/count"
(kanna_store "$wt" thing k2 slow two >"$dir/first" 2>/dev/null) & first=$!
(kanna_store "$wt" thing k2 slow two >"$dir/second" 2>/dev/null) & second=$!
wait "$first" "$second"
[[ "$(wc -l <"$dir/count" | tr -d ' ')" == 1 ]] || fail "two at once: built $(wc -l <"$dir/count") times"
[[ "$(cat "$dir/first")" == "$store/thing/k2" && "$(cat "$dir/second")" == "$store/thing/k2" ]] || fail "two at once: $(cat "$dir/first") and $(cat "$dir/second")"

kanna_store "$wt" thing k3 broken >/dev/null 2>&1 && fail "failed build: exit 0"
[[ -z "$(ls "$store/thing" | grep k3)" ]] || fail "failed build: left $(ls "$store/thing" | grep k3)"
[[ "$(kanna_store "$wt" thing k3 slow three 2>/dev/null)" == "$store/thing/k3" ]] || fail "after a failed build: didn't build"

sh -c 'exit 0' & dead=$!; wait "$dead"
mkdir "$store/thing/k4.lock" && echo "$dead" >"$store/thing/k4.lock/pid"
[[ "$(kanna_store "$wt" thing k4 slow four 2>/dev/null)" == "$store/thing/k4" ]] || fail "stale lock: didn't take it over"

sleep 30 & live=$!; disown "$live"; pids+=("$live")
mkdir "$store/thing/k5.lock" && echo "$live" >"$store/thing/k5.lock/pid"
(kanna_store "$wt" thing k5 slow five >"$dir/waited" 2>"$dir/said") & waiter=$!
sleep 1
[[ ! -d "$store/thing/k5" ]] || fail "live lock: built while it was held"
grep -q "Waiting for pid $live" "$dir/said" || fail "live lock: didn't say who it waits for: $(cat "$dir/said")"
kill "$live"
wait "$waiter"
[[ "$(cat "$dir/waited")" == "$store/thing/k5" ]] || fail "live lock: didn't build once it was free"

link="$(cd "$wt" && kanna_targets "$wt" 2>/dev/null; echo "$wt/target")"
kanna_store_use "$store/thing/k1" "$wt/target/thing"
[[ "$(readlink "$wt/target/thing")" == "$store/thing/k1" ]] || fail "worktree: didn't link the entry: $(ls -l "$wt/target/thing")"
kanna_store_use "$store/thing/k1" "$main/target/thing"
[[ "$(readlink "$main/target/thing")" == "$store/thing/k1" ]] || fail "main checkout: didn't link the entry: $(ls -l "$main/target/thing")"
kanna_store_use "$store/thing/k2" "$main/target/thing"
[[ "$(readlink "$main/target/thing")" == "$store/thing/k2" ]] || fail "main checkout: didn't relink for a new key"

nested() { mkdir -p "$1/include/ghostty/vt" && echo "$2" >"$1/include/ghostty/vt/h.h" && echo "$2" >"$1/out"; }
rm "$main/target/thing" && nested "$main/target/thing" old && chmod -R a-w "$main/target/thing"
kanna_store_use "$store/thing/k1" "$main/target/thing" 2>"$dir/said" || fail "old read-only copy: exit $?: $(cat "$dir/said")"
[[ "$(readlink "$main/target/thing")" == "$store/thing/k1" ]] || fail "old read-only copy: didn't replace it with a link"

config "/Volumes/kanna-no-volume-$$/kanna-targets"
fallback="$(kanna_store "$main" thing k1 slow internal 2>/dev/null)" || fail "unplugged: exit $?"
[[ "$fallback" == "$main/target/_shared/thing/k1" && "$(cat "$fallback/out")" == internal ]] || fail "unplugged: didn't build in the internal store: $fallback"
kanna_store_use "$fallback" "$main/target/thing"
[[ "$(cat "$main/target/thing/out")" == internal ]] || fail "unplugged: didn't relink to the internal store"
config "$root"

nested "$dir/entry" cloned && chmod -R a-w "$dir/entry"
mkdir -p "$dir/clone/include/ghostty" && chmod -R a-w "$dir/clone"
kanna_clone "$dir/entry" "$dir/clone" 2>"$dir/said" || fail "clone over a read-only leftover: exit $?: $(cat "$dir/said")"
[[ "$(cat "$dir/clone/include/ghostty/vt/h.h" 2>/dev/null)" == cloned && -w "$dir/clone/include/ghostty/vt" ]] || fail "clone over a read-only leftover: $(ls -R "$dir/clone")"

cp() {
  if [[ "$1" == -c ]]; then
    local from="${*: -2:1}" to="${*: -1}"
    (cd "$from" && find . -type d) | while IFS= read -r d; do mkdir -p "$to/$d"; done
    chmod -R a-w "$to"
    echo "cp: $to/out: clonefile failed: Cross-device link" >&2
    return 1
  fi
  command cp "$@"
}
kanna_clone "$dir/entry" "$dir/copied" 2>"$dir/said" || fail "no clones: exit $?: $(cat "$dir/said")"
[[ "$(cat "$dir/copied/include/ghostty/vt/h.h" 2>/dev/null)" == cloned && -w "$dir/copied/include/ghostty/vt" && -w "$dir/copied/out" ]] || fail "no clones: didn't copy, or the copy is read-only: $(ls -lR "$dir/copied")"
unset -f cp

if hdiutil create -size 16m -fs APFS -volname kanna-store-test -quiet "$dir/other.dmg" 2>/dev/null &&
   hdiutil attach -nobrowse -noverify -mountpoint "$dir/other" -quiet "$dir/other.dmg" 2>/dev/null; then
  trap 'hdiutil detach -force -quiet "$dir/other" 2>/dev/null; for p in ${pids[@]+"${pids[@]}"}; do kill "$p" 2>/dev/null; done; chmod -R u+w "$dir"; rm -rf "$dir"' EXIT
  nested "$dir/other/entry" far && chmod -R a-w "$dir/other/entry"
  kanna_clone "$dir/other/entry" "$dir/far" 2>"$dir/said" || fail "another volume: exit $?: $(cat "$dir/said")"
  [[ "$(cat "$dir/far/include/ghostty/vt/h.h" 2>/dev/null)" == far && -w "$dir/far/include/ghostty/vt" ]] || fail "another volume: $(ls -R "$dir/far")"
  chmod -R u+w "$dir/other/entry"
else
  echo "skip: no disk image (hdiutil can't attach here); the cp -c failure above stands in for it"
fi

old() { touch -h -t 202001010000 "$1"; }
mkdir -p "$store/sccache" && old "$store/sccache"
for k in k1 k2 k3 k4 k5; do old "$store/thing/$k"; done
mkdir "$store/thing/k3.lock" && echo $$ >"$store/thing/k3.lock/pid"
chmod u+w "$store/thing" && mkdir "$store/thing/k9.tmp-$dead" "$store/thing/k8.tmp-$$"
kanna_store "$wt" thing k6 slow six >/dev/null 2>&1
kanna_store_prune "$wt" 2>/dev/null
[[ -d "$store/thing/k1" ]] || fail "prune: removed an entry a worktree links to"
[[ ! -e "$store/thing/k2" && ! -e "$store/thing/k4" && ! -e "$store/thing/k5" ]] || fail "prune: kept unlinked old entries: $(ls "$store/thing")"
[[ -d "$store/thing/k3" ]] || fail "prune: removed a locked entry"
[[ -d "$store/thing/k6" ]] || fail "prune: removed an entry used today"
[[ ! -e "$store/thing/k9.tmp-$dead" && -d "$store/thing/k8.tmp-$$" ]] || fail "prune: temp folders: $(ls "$store/thing")"
[[ -d "$store/sccache" ]] || fail "prune: removed sccache"
rm -rf "$store/thing/k3.lock"

config "$root"
[[ -z "$(kanna_targets_floor_gb "$wt")" ]] || fail "settings: a threshold with no build.json or build.local.json"
printf '{"free": 40, "targets": "%s"}\n' "$dir/elsewhere" >"$wt/build.json"
[[ "$(kanna_targets_floor_gb "$wt")" == 40 ]] || fail "settings: build.json's default isn't used"
[[ "$(kanna_targets_root "$wt")" == "$root" ]] || fail "settings: targets came from build.json"
config "$root" 70
[[ "$(kanna_targets_floor_gb "$wt")" == 70 ]] || fail "settings: build.local.json doesn't override build.json"
rm "$wt/build.json"

repo="$root/repo"
make_folder() { mkdir -p "$repo/$1/debug" && echo built >"$repo/$1/debug/out" && touch -t "$2" "$repo/$1/.used"; }
for name in task-old task-new task-run; do worktree "$name" >/dev/null; done
make_folder task-old 202001010000
make_folder task-new 202501010000
make_folder task-run 202001010000
make_folder task-orphan 202501010000
mkdir -p "$repo/_main/release"
(cd "$main/.kanna-worktrees/task-run" && exec sleep 60) & pids+=("$!"); disown "$!"
kanna_targets_free_gb() { echo $((250 - 50 * $(ls "$repo" | grep -cv '^_'))); }
config "$root" 100
unset KANNA_EVICT_DONE
(cd "$wt" && kanna_evict "$wt") 2>"$dir/said"
[[ ! -e "$repo/task-orphan" ]] || fail "evict: kept the folder of a worktree that's gone"
[[ ! -e "$repo/task-old" ]] || fail "evict: kept the least recently used folder"
[[ -d "$repo/task-new" ]] || fail "evict: removed more than it needed: $(cat "$dir/said")"
unset KANNA_EVICT_DONE
config "$root" 100000
(cd "$wt" && kanna_evict "$wt") 2>"$dir/said"
[[ ! -e "$repo/task-new" ]] || fail "evict: kept a stopped task's folder under the threshold"
[[ -d "$repo/task-run" ]] || fail "evict: removed a running task's folder"
[[ -d "$repo/task-a" ]] || fail "evict: removed the building worktree's folder"
[[ -d "$repo/_main/release" && -d "$store/thing/k1" ]] || fail "evict: removed _main or the store"
[[ ! -e "$store/.evict.lock" ]] || fail "evict: left its lock"

unset KANNA_EVICT_DONE
mkdir -p "$repo/task-held" && mkdir "$store/.evict.lock" && echo $$ >"$store/.evict.lock/pid"
(kanna_evict "$wt") 2>/dev/null
[[ -d "$repo/task-held" ]] || fail "evict: ran while another eviction held the lock"
rm -rf "$store/.evict.lock"

unset KANNA_EVICT_DONE
config "$root" 100000
kanna_running_paths() { return 1; }
(kanna_evict "$wt") 2>"$dir/said"
[[ -d "$repo/task-held" ]] || fail "evict: removed a folder without knowing what runs"
grep -q "removing nothing" "$dir/said" || fail "evict: didn't say why it removed nothing: $(cat "$dir/said")"

config "$root"
lay="$(worktree task-layout)" && (kanna_targets "$lay") 2>/dev/null
[[ -d "$lay/target" && ! -L "$lay/target" ]] || fail "layout: target/ isn't a folder on this disk: $(ls -ld "$lay/target")"
for n in debug kanna-build signed; do
  [[ "$(readlink "$lay/target/$n")" == "$repo/task-layout/$n" && -d "$repo/task-layout/$n" ]] || fail "layout: $n isn't linked to the volume: $(ls -l "$lay/target")"
done
[[ -f "$repo/task-layout/.used" ]] || fail "layout: didn't touch .used"
mkdir -p "$lay/target/Kanna.app/Contents" "$lay/target/e2e-kanna" "$lay/target/tmp" && echo t >"$lay/target/CACHEDIR.TAG"
(kanna_targets "$lay") 2>/dev/null
[[ -d "$lay/target/Kanna.app/Contents" && ! -L "$lay/target/Kanna.app" && -d "$lay/target/e2e-kanna" && ! -L "$lay/target/e2e-kanna" ]] || fail "layout: moved the app or e2e-kanna to the volume: $(ls -l "$lay/target")"
[[ "$(readlink "$lay/target/tmp")" == "$repo/task-layout/tmp" && -f "$lay/target/CACHEDIR.TAG" && ! -L "$lay/target/CACHEDIR.TAG" ]] || fail "layout: a new folder isn't moved, or a file is: $(ls -l "$lay/target")"

old="$(worktree task-oldlayout)" && mkdir -p "$repo/task-oldlayout/debug/deps" "$repo/task-oldlayout/Kanna.app/Contents" "$repo/task-oldlayout/ghostty-vt/x" && echo dep >"$repo/task-oldlayout/debug/deps/d" && ln -s "$repo/task-oldlayout" "$old/target"
(kanna_targets "$old") 2>/dev/null
[[ -d "$old/target" && ! -L "$old/target" ]] || fail "old layout: target/ is still a link"
[[ "$(cat "$old/target/debug/deps/d" 2>/dev/null)" == dep && "$(readlink "$old/target/debug")" == "$repo/task-oldlayout/debug" ]] || fail "old layout: lost debug/: $(ls -l "$old/target")"
[[ ! -e "$repo/task-oldlayout/Kanna.app" && ! -e "$repo/task-oldlayout/ghostty-vt" ]] || fail "old layout: left the app or ghostty-vt on the volume: $(ls "$repo/task-oldlayout")"

mkdir -p "$old/target/Kanna.app"
config "/Volumes/kanna-no-volume-$$/kanna-targets" && mv "$root" "$root.unplugged"
(kanna_targets "$old") 2>/dev/null
mv "$root.unplugged" "$root"
[[ ! -e "$old/target/debug" && ! -L "$old/target/debug" && -d "$old/target/Kanna.app" ]] || fail "unplugged: kept a link to the missing volume, or removed the app: $(ls -l "$old/target")"
mkdir -p "$old/target/debug/deps" && echo offline >"$old/target/debug/deps/o"
config "$root"
(kanna_targets "$old") 2>/dev/null
[[ "$(readlink "$old/target/debug")" == "$repo/task-oldlayout/debug" && "$(cat "$repo/task-oldlayout/debug/deps/o" 2>/dev/null)" == offline ]] || fail "plugged back: didn't move what it built to the volume: $(ls -l "$old/target")"
rm -rf "$repo/task-layout" "$repo/task-oldlayout"

builds=0
cargo() {
  [[ "$1" == build ]] && builds=$((builds + 1)) && echo built >>"$dir/cargo-builds"
  mkdir -p "$CARGO_TARGET_DIR/debug/.fingerprint/dep-x" "$CARGO_TARGET_DIR/debug/.fingerprint/kanna-daemon-1" "$CARGO_TARGET_DIR/debug/deps" "$CARGO_TARGET_DIR/debug/incremental/kanna"
  echo dep >"$CARGO_TARGET_DIR/debug/deps/libdep_x.rlib"; echo ours >"$CARGO_TARGET_DIR/debug/deps/libkanna_mux.rlib"; echo bin >"$CARGO_TARGET_DIR/debug/kanna-daemon"
}
printf 'lock 1\n' >"$main/Cargo.lock" && printf '[workspace]\n' >"$main/Cargo.toml"
git -C "$main" add Cargo.lock Cargo.toml && git -C "$main" -c user.email=e@e -c user.name=e commit -q -m lock
config "$root"
seeded="$(worktree task-seeded)" && (kanna_targets "$seeded") 2>/dev/null
rm -f "$dir/cargo-builds"
kanna_cargo_seed "$seeded" "" 15.0 2>/dev/null
[[ "$(wc -l <"$dir/cargo-builds" | tr -d ' ')" == 1 ]] || fail "seed: main's Cargo.lock didn't build one"
[[ -f "$seeded/target/debug/deps/libdep_x.rlib" && -d "$seeded/target/debug/.fingerprint/dep-x" ]] || fail "seed: the worktree didn't get the dependencies"
[[ ! -e "$seeded/target/debug/deps/libkanna_mux.rlib" && ! -e "$seeded/target/debug/.fingerprint/kanna-daemon-1" && ! -e "$seeded/target/debug/incremental" && ! -e "$seeded/target/debug/kanna-daemon" ]] || fail "seed: carried our own crates: $(ls -R "$seeded/target/debug")"
[[ "$(cat "$seeded/target/debug/macos-deployment-target")" == 15.0 && -w "$seeded/target/debug/deps/libdep_x.rlib" ]] || fail "seed: no stamp, or read-only"
second="$(worktree task-second)" && (kanna_targets "$second") 2>/dev/null
kanna_cargo_seed "$second" "" 15.0 2>/dev/null
[[ "$(wc -l <"$dir/cargo-builds" | tr -d ' ')" == 1 && -f "$second/target/debug/deps/libdep_x.rlib" ]] || fail "seed: a second worktree built again, or got nothing"
bumped="$(worktree task-bumped)" && (kanna_targets "$bumped") 2>/dev/null && printf 'lock 2\n' >"$bumped/Cargo.lock"
kanna_cargo_seed "$bumped" "" 15.0 2>/dev/null
[[ "$(wc -l <"$dir/cargo-builds" | tr -d ' ')" == 1 ]] || fail "seed: a worktree's own Cargo.lock built a seed"
[[ -f "$bumped/target/debug/deps/libdep_x.rlib" ]] || fail "seed: a worktree's own Cargo.lock didn't start from main's seed"
echo mine >"$second/target/debug/deps/libdep_x.rlib"
kanna_cargo_seed "$second" "" 15.0 2>/dev/null
[[ "$(cat "$second/target/debug/deps/libdep_x.rlib")" == mine ]] || fail "seed: replaced a worktree's own build"
kanna_cargo_seed "$main" "" 15.0 2>/dev/null
[[ ! -e "$main/target/debug" && ! -e "$main/target/release" ]] || fail "seed: seeded the main checkout"
caller="$(worktree task-caller)" && (kanna_targets "$caller") 2>/dev/null
triple=caller key=caller stamp=caller
kanna_cargo_seed "$caller" "" 15.0 2>/dev/null
kanna_cargo_stamp "$caller" 15.0 2>/dev/null
[[ "$triple $key $stamp" == "caller caller caller" ]] || fail "seed: changed the build scripts' variables: $triple $key $stamp"
fresh="$(worktree task-fresh)" && rm -rf "$fresh/target"
(set -e; kanna_cargo_seed "$fresh" "" 15.0; echo done >"$dir/fresh-seeded") 2>/dev/null
[[ -f "$dir/fresh-seeded" && -f "$fresh/target/debug/deps/libdep_x.rlib" && ! -e "$fresh/target/debug.seeding" ]] || fail "seed: under set -e, a worktree with no target/ stopped or got nothing: $(ls -R "$fresh/target" 2>&1)"

late="$(worktree task-late)" && (kanna_targets "$late") 2>/dev/null && printf 'lock 3\n' >"$late/Cargo.lock"
git -C "$late" -c user.email=e@e -c user.name=e commit -q -am "lock 3"
git -C "$main" merge -q --ff-only task-late
unbuilding="$(worktree task-unbuilding)" && (kanna_targets "$unbuilding") 2>/dev/null
KANNA_SEED_BUILD=0 kanna_cargo_seed "$unbuilding" "" 15.0 2>/dev/null
[[ "$(wc -l <"$dir/cargo-builds" | tr -d ' ')" == 1 && -f "$unbuilding/target/debug/deps/libdep_x.rlib" ]] || fail "seed: setup built a seed, or didn't start from the newest one"
kanna_cargo_seed_ensure "$late" "" 15.0 2>/dev/null
[[ "$(wc -l <"$dir/cargo-builds" | tr -d ' ')" == 2 && "$(ls "$store/cargo" | grep -vc '\.')" == 2 ]] || fail "seed: a built-up worktree asked for its Cargo.lock's seed and none was built: $(ls "$store/cargo")"
kanna_cargo_seed_ensure "$late" "" 15.0 2>/dev/null
[[ "$(wc -l <"$dir/cargo-builds" | tr -d ' ')" == 2 ]] || fail "seed: built the same seed twice"
newest="$(cd "$store/cargo" && ls -dt -- *-* | grep -v '\.' | head -1)"
for seed in "$store/cargo"/*; do old "$seed"; done
touch -h -t 202001020000 "$store/cargo/$newest"
KANNA_SEED_GRACE_MIN=99999999 kanna_store_prune "$wt" 2>/dev/null
[[ "$(ls "$store/cargo" | grep -v '\.')" == "$newest" ]] || fail "prune: the seeds left are $(ls "$store/cargo"), not the newest $newest alone"
kanna_store_prune "$wt" 2>/dev/null
[[ -z "$(ls "$store/cargo" | grep -v '\.')" ]] || fail "prune: kept a seed nothing used for a month: $(ls "$store/cargo")"

built="$dir/built/debug" && mkdir -p "$built/deps" "$built/incremental/kanna-old/s-1" "$built/incremental/kanna-now/s-1"
for o in a-1.s1.c1 a-1.s1.c2 a-1.s2.c1 b-2.s9.c1; do echo o >"$built/deps/$o.rcgu.o"; done
old "$built/deps/a-1.s1.c1.rcgu.o"; old "$built/deps/a-1.s1.c2.rcgu.o"; old "$built/deps/b-2.s9.c1.rcgu.o"; old "$built/incremental/kanna-old"
echo lib >"$built/deps/liba-1.rlib" && old "$built/deps/liba-1.rlib"
kanna_trim_build "$built" 2>"$dir/said"
[[ "$(ls "$built/deps" | tr '\n' ' ')" == "a-1.s2.c1.rcgu.o b-2.s9.c1.rcgu.o liba-1.rlib " ]] || fail "trim: deps holds $(ls "$built/deps" | tr '\n' ' ')"
[[ "$(ls "$built/incremental")" == kanna-now ]] || fail "trim: incremental holds $(ls "$built/incremental")"
grep -q "2 object files of earlier builds, 1 incremental" "$dir/said" || fail "trim: said $(cat "$dir/said")"
kanna_trim_build "$built" 2>"$dir/said"
[[ ! -s "$dir/said" ]] || fail "trim: a second pass said $(cat "$dir/said")"

packages="$main/target/kanna-build"
mkdir -p "$packages/repositories/r" "$packages/checkouts/c"
printf '{"path": "%s", "scratch": "%s"}\n' "$main/apps/kanna" "$packages/artifacts/sparkle/Sparkle.xcframework" >"$packages/workspace-state.json"
unbuilt="$(worktree task-unbuilt)"
(kanna_borrow_swiftpm "$unbuilt" >/dev/null)
[[ ! -e "$unbuilt/target/kanna-build" ]] || fail "borrow: borrowed packages without their artifacts"
mkdir -p "$packages/artifacts/sparkle/Sparkle.xcframework"
borrower="$(worktree task-borrower)"
(kanna_borrow_swiftpm "$borrower" >/dev/null)
[[ -d "$borrower/target/kanna-build/repositories/r" && -d "$borrower/target/kanna-build/checkouts/c" ]] || fail "borrow: no packages"
[[ -d "$borrower/target/kanna-build/artifacts/sparkle/Sparkle.xcframework" ]] || fail "borrow: no artifacts"
[[ "$(cat "$borrower/target/kanna-build/workspace-state.json")" == "{\"path\": \"$borrower/apps/kanna\", \"scratch\": \"$borrower/target/kanna-build/artifacts/sparkle/Sparkle.xcframework\"}" ]] || fail "borrow: state says $(cat "$borrower/target/kanna-build/workspace-state.json")"
(kanna_borrow_swiftpm "$borrower" other-triple >/dev/null)
[[ "$(cat "$borrower/target/other-triple/kanna-build/workspace-state.json")" == *"\"$borrower/target/other-triple/kanna-build/artifacts/sparkle/Sparkle.xcframework\""* ]] || fail "borrow: another architecture's state says $(cat "$borrower/target/other-triple/kanna-build/workspace-state.json")"
linked="$(worktree task-linked)" && (kanna_targets "$linked") 2>/dev/null
[[ -L "$linked/target/kanna-build" ]] || fail "borrow: the worktree's kanna-build isn't a link to the volume: $(ls -la "$linked/target")"
(kanna_borrow_swiftpm "$linked" >/dev/null)
[[ -L "$linked/target/kanna-build" && -d "$linked/target/kanna-build/checkouts/c" && "$(cat "$linked/target/kanna-build/workspace-state.json")" == *"\"$linked/target/kanna-build/artifacts/"* ]] || fail "borrow: a worktree whose kanna-build is on the volume got nothing: $(ls -la "$linked/target/kanna-build/" 2>&1)"
echo mine >"$linked/target/kanna-build/workspace-state.json"
(kanna_borrow_swiftpm "$linked" >/dev/null)
[[ "$(cat "$linked/target/kanna-build/workspace-state.json")" == mine ]] || fail "borrow: replaced a worktree's own packages"

tagged="$dir/tagged"
git init -q "$tagged" && git -C "$tagged" -c user.email=e@e -c user.name=e commit -q --allow-empty -m first
mkdir -p "$tagged/scripts" "$dir/bin" "$tagged/target/tarball"
cp "$scripts"/{env,store,build-ghosttykit,build-ghostty-vt}.sh "$tagged/scripts/"
printf '#!/bin/sh\n[ "$1" = version ] && { echo "%s"; exit; }\nprintf "%%s\\n" "$@" >"%s"\nexit 1\n' "$KANNA_ZIG_VERSION" "$dir/zig-args" >"$dir/bin/zig" && chmod +x "$dir/bin/zig"
git -C "$tagged" tag ios/v9.9.9-staging.1
tarball="$tagged/target/tarball"
printf '.{\n    .name = .ghostty,\n    .version = "1.2.3-dev",\n}\n' >"$tarball/build.zig.zon"
clone="$tagged/target/clone" && command cp -R "$tarball" "$clone"
git init -q "$clone" && git -C "$clone" -c user.email=e@e -c user.name=e commit -q --allow-empty -m ghostty
for source in "$tarball" "$clone"; do
  want=1.2.3-dev+0000000
  [[ "$source" == "$clone" ]] && want="1.2.3-dev+$(git -C "$clone" rev-parse --short=7 HEAD)"
  for build in "build-ghosttykit.sh" "build-ghostty-vt.sh $(kanna_host_triple)"; do
    rm -f "$dir/zig-args"
    PATH="$dir/bin:$PATH" GHOSTTY_SOURCE_DIR="$source" bash "$tagged/scripts/"$build --into "$tagged/target/ghostty-out" >"$dir/said" 2>&1
    grep -qxF -- "-Dversion-string=$want" "$dir/zig-args" 2>/dev/null || fail "ghostty version: ${build%% *} from $(basename "$source") didn't give Zig $want: $(cat "$dir/zig-args" "$dir/said" 2>&1)"
  done
done

[[ $failed == 0 ]] && echo "store: ok"
exit "$failed"
