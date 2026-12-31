#!/usr/bin/env bash
set -uo pipefail

scripts="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
dir="$(mktemp -d "${TMPDIR:-/tmp}/kanna-targets.XXXXXX")" && dir="$(cd "$dir" && pwd -P)" || exit 1
image=""
pids=()
cleanup() {
  for p in ${pids[@]+"${pids[@]}"}; do kill "$p" 2>/dev/null; done
  [[ -n "$image" ]] && hdiutil detach -force "$image" >/dev/null 2>&1
  chmod -R u+w "$dir" 2>/dev/null; rm -rf "$dir"
}
trap cleanup EXIT
failed=0
fail() { echo "FAIL: $*"; failed=1; }

main="$dir/repo"
mkdir -p "$main/src" "$main/apps/kanna"
printf '[package]\nname = "probe"\nversion = "0.1.0"\nedition = "2021"\n\n[profile.release]\n\n[profile.fast]\ninherits = "release"\n' >"$main/Cargo.toml"
echo 'pub fn probe() -> u32 { 7 }' >"$main/src/lib.rs"
mkdir -p "$main/tests" && printf '#[test]\nfn t() { assert_eq!(probe::probe(), 7); }\n' >"$main/tests/t.rs"
echo '// swift-tools-version:5.9' >"$main/apps/kanna/Package.swift"
cp "$scripts/../apps/kanna/.gitignore" "$main/apps/kanna/.gitignore"
printf 'target/\n/target\nCargo.lock\n/build.local.json\n.kanna-worktrees/\n' >"$main/.gitignore"
git init -q -b main "$main" && git -C "$main" add -A && git -C "$main" -c user.email=e@e -c user.name=e commit -q -m first || exit 1
config() { printf '{"targets": "%s"}\n' "$1" >"$main/build.local.json"; }
worktree() { git -C "$main" worktree add -q "$main/.kanna-worktrees/$1" -b "$1" >/dev/null 2>&1 && echo "$main/.kanna-worktrees/$1"; }
setup() { (cd "$1" && KANNA_WORKTREE="$1" "$scripts/setup.sh") >"$dir/said" 2>&1; }
targets() { (cd "$main" && KANNA_CLI="$dir/kanna" "$scripts/targets.sh" "$@") >"$dir/said" 2>&1; }
real_dirs() {
  { find "$1/target" -mindepth 1 -maxdepth 1 -type d ! -name '*.app' ! -name e2e-kanna ! -name ghostty-vt ! -name _shared 2>/dev/null
    [[ -d "$1/apps/kanna/.build" && ! -L "$1/apps/kanna/.build" ]] && echo "$1/apps/kanna/.build"; } | sed "s#^$1/##"
}
ps -p $$ >/dev/null 2>&1 || { echo "skip: ps isn't allowed here, and move refuses without it"; exit 0; }
installed_ios="$(rustup target list --installed 2>/dev/null | grep -x aarch64-apple-ios)"

volume="kanna-targets-test-$$"
if hdiutil create -quiet -size 64m -fs APFS -volname "$volume" "$dir/vol.dmg" 2>/dev/null &&
  image="$(hdiutil attach -nobrowse -mountpoint "/Volumes/$volume" "$dir/vol.dmg" 2>/dev/null | awk '/\/Volumes\// { print $1; exit }')" && [[ -n "$image" ]]; then
  root="/Volumes/$volume/kanna-targets"
  unplug() { hdiutil detach -quiet "$image" || hdiutil detach -quiet -force "$image"; }
  plug() { image="$(hdiutil attach -nobrowse -mountpoint "/Volumes/$volume" "$dir/vol.dmg" | awk '/\/Volumes\// { print $1; exit }')"; }
  echo "volume: a disk image at /Volumes/$volume"
else
  image=""
  root="$dir/volume/kanna-targets"
  unplug() { mv "$dir/volume" "$dir/volume.off" && config "/Volumes/$volume/kanna-targets"; }
  plug() { mv "$dir/volume.off" "$dir/volume" && config "$root"; }
  echo "volume: a folder, with /Volumes/$volume standing in while it's unplugged (hdiutil can't attach here)"
fi
mkdir -p "$root"
config "$root"
repo="$root/repo"

printf '#!/bin/sh\necho "{\\"tasks\\": [], \\"shelf\\": [{\\"task\\": \\"task-11111111\\"}], \\"merging\\": []}"\n' >"$dir/kanna" && chmod +x "$dir/kanna"

config ""
studio="$(worktree task-00000000)"
setup "$studio" || fail "targets unset: setup exit $?"
[[ ! -e "$studio/target" ]] || fail "targets unset: setup made target/: $(ls -la "$studio/target")"
config "$root"

wt="$(worktree task-11111111)"
setup "$wt" || fail "setup: exit $?: $(cat "$dir/said")"
for name in debug release fast tmp doc kanna-version ios kanna-build signed ${installed_ios:+aarch64-apple-ios}; do
  [[ "$(readlink "$wt/target/$name")" == "$repo/task-11111111/$name" ]] || fail "setup: target/$name isn't a link to the volume: $(ls -l "$wt/target/$name" 2>&1)"
done
[[ "$(readlink "$wt/apps/kanna/.build")" == "$repo/task-11111111/swiftpm" ]] || fail "setup: apps/kanna/.build isn't a link to the volume: $(ls -la "$wt/apps/kanna" 2>&1)"
[[ ! -e "$wt/target/swiftpm" && ! -L "$wt/target/swiftpm" ]] || fail "setup: linked swiftpm into target/ too"
[[ -z "$(git -C "$wt" status --porcelain)" ]] || fail "setup: git sees the links: $(git -C "$wt" status --porcelain)"

(cd "$wt" && cargo build -q && cargo test -q >/dev/null 2>&1 && cargo build -q --profile fast) 2>"$dir/cargo" || fail "plain cargo: $(cat "$dir/cargo")"
[[ -n "$installed_ios" ]] && { (cd "$wt" && cargo build -q --release --target aarch64-apple-ios) 2>>"$dir/cargo" || fail "plain cargo for iOS: $(cat "$dir/cargo")"; }
(cd "$wt" && CARGO_TARGET_DIR="$wt/target/kanna-version" cargo build -q) 2>>"$dir/cargo" || fail "kanna-version: $(cat "$dir/cargo")"
mkdir -p "$wt/apps/kanna/.build/debug" && echo built >"$wt/apps/kanna/.build/debug/app"
[[ -z "$(real_dirs "$wt")" ]] || fail "plain cargo and swift: left folders on this disk: $(real_dirs "$wt")"
[[ -f "$repo/task-11111111/debug/libprobe.rlib" && -d "$repo/task-11111111/tmp" && -f "$repo/task-11111111/swiftpm/debug/app" ]] || fail "plain cargo and swift: the volume doesn't have the build: $(ls -R "$repo/task-11111111" | head -20)"
[[ -z "$installed_ios" || -f "$repo/task-11111111/aarch64-apple-ios/release/libprobe.rlib" ]] || fail "iOS: the volume doesn't have target/aarch64-apple-ios"

old="$(worktree task-22222222)"
mkdir -p "$old/target/debug" "$old/target/aarch64-apple-ios-sim/release" "$old/target/Kanna.app/Contents" "$old/apps/kanna/.build"
echo stray >"$old/target/debug/out"; echo sim >"$old/target/aarch64-apple-ios-sim/release/lib.a"; echo app >"$old/apps/kanna/.build/out"
targets report || fail "report: exit $?"
grep -q "task-22222222  \[aarch64-apple-ios-sim debug apps/kanna/.build\]" "$dir/said" || fail "report: didn't name the stray folders: $(cat "$dir/said")"
grep -E "^[^ ]+ +[^ ]+ +[^ ]+ +ended +.kanna-worktrees/task-22222222" -q "$dir/said" || fail "report: didn't say task-22222222 ended: $(cat "$dir/said")"
grep -E "live +.kanna-worktrees/task-11111111" -q "$dir/said" || fail "report: didn't say task-11111111 is live"

unplug || fail "unplug"
wt2="$(worktree task-33333333)"
printf '#!/bin/sh\necho "{\\"tasks\\": [{\\"task\\": \\"task-33333333\\"}], \\"shelf\\": [{\\"task\\": \\"task-11111111\\"}, {\\"task\\": \\"task-22222222\\"}], \\"merging\\": []}"\n' >"$dir/kanna"
setup "$wt2" || fail "unplugged: setup exit $?"
(cd "$wt2" && cargo build -q) 2>"$dir/cargo" || fail "unplugged: plain cargo: $(cat "$dir/cargo")"
(. "$scripts/env.sh" && kanna_targets "$wt") 2>/dev/null
[[ ! -L "$wt/target/debug" && ! -L "$wt/apps/kanna/.build" ]] || fail "unplugged: kept links to the missing volume"
(cd "$wt" && cargo build -q) 2>"$dir/cargo" || fail "unplugged: plain cargo after a script: $(cat "$dir/cargo")"
mkdir -p "$main/target/_shared/ghosttykit/k1" && echo kit >"$main/target/_shared/ghosttykit/k1/lib" && chmod -R a-w "$main/target/_shared/ghosttykit/k1"
ln -s "$main/target/_shared/ghosttykit/k1" "$wt2/target/ghosttykit"
[[ -f "$wt2/target/debug/libprobe.rlib" && ! -L "$wt2/target/debug" ]] || fail "unplugged: didn't build on this disk: $(ls -l "$wt2/target")"
gone="$(worktree task-44444444)" && mkdir -p "$gone/target/debug" "$gone/target/Kanna.app" "$gone/apps/kanna/.build" && ln -s "$root/repo/task-44444444/tmp" "$gone/target/tmp"
elsewhere="$(worktree task-55555555)" && mkdir -p "$dir/outside/debug" && echo keep >"$dir/outside/debug/out" && ln -s "$dir/outside" "$elsewhere/target"
targets sweep || fail "unplugged sweep: exit $?: $(cat "$dir/said")"
[[ ! -e "$gone/target/debug" && ! -e "$gone/target/Kanna.app" && ! -e "$gone/apps/kanna/.build" && -L "$gone/target/tmp" ]] || fail "unplugged sweep: didn't remove the ended task's folders, or removed its links: $(ls -la "$gone/target" "$gone/apps/kanna")"
[[ -f "$dir/outside/debug/out" ]] || fail "unplugged sweep: followed a target/ link out of the worktree"
[[ -d "$wt2/target/debug" && -d "$old/target/debug" ]] || fail "unplugged sweep: removed a live task's build, or task-22222222's"
targets move || fail "unplugged: move exit $?"
grep -q "isn't mounted" "$dir/said" || fail "unplugged: move didn't say the volume isn't mounted: $(cat "$dir/said")"
[[ -d "$wt2/target/debug" && ! -L "$wt2/target/debug" ]] || fail "unplugged: move moved something"

printf '#!/bin/sh\necho "{\\"tasks\\": [{\\"task\\": \\"task-33333333\\"}], \\"shelf\\": [{\\"task\\": \\"task-11111111\\"}, {\\"task\\": \\"task-44444444\\"}, {\\"task\\": \\"task-55555555\\"}], \\"merging\\": []}"\n' >"$dir/kanna"
plug || fail "plug"
targets move --dry-run || fail "dry run: exit $?"
grep -q "Would move .kanna-worktrees/task-33333333/target/debug" "$dir/said" || fail "dry run: didn't list task-33333333's debug: $(cat "$dir/said")"
grep -q "Would move target/_shared/ghosttykit/k1\|Would move .*_shared/ghosttykit/k1" "$dir/said" || fail "dry run: didn't list the store entry: $(cat "$dir/said")"
grep -q "task-22222222.*its task has ended" "$dir/said" || fail "dry run: didn't leave the ended task's folders: $(cat "$dir/said")"
[[ -d "$wt2/target/debug" && ! -L "$wt2/target/debug" && -d "$main/target/_shared/ghosttykit/k1" ]] || fail "dry run: changed something"

bash -c 'sleep 30; : "$0"' "$wt/target/debug/held" & pids+=($!)
sleep 0.3
targets move || fail "move: exit $?: $(cat "$dir/said")"
grep -q "Leaving .kanna-worktrees/task-11111111/target/debug.*a build is running" "$dir/said" || fail "move: didn't leave the busy worktree: $(cat "$dir/said")"
[[ -d "$wt/target/debug" && ! -L "$wt/target/debug" ]] || fail "move: moved the busy worktree's debug"
kill "${pids[@]}" 2>/dev/null; wait 2>/dev/null; pids=()
[[ "$(readlink "$wt2/target/debug")" == "$repo/task-33333333/debug" && -f "$repo/task-33333333/debug/libprobe.rlib" ]] || fail "move: task-33333333's debug isn't on the volume: $(ls -l "$wt2/target")"
[[ "$(readlink "$wt2/target/ghosttykit")" == "$root/_shared/ghosttykit/k1" && "$(cat "$root/_shared/ghosttykit/k1/lib")" == kit ]] || fail "move: the store entry didn't move and relink: $(ls -l "$wt2/target/ghosttykit")"
[[ ! -e "$main/target/_shared/ghosttykit/k1" ]] || fail "move: left the store entry on this disk"
[[ -d "$old/target/debug" && ! -L "$old/target/debug" ]] || fail "move: moved an ended task's folder"
targets move || fail "move again: exit $?"
[[ -z "$(real_dirs "$wt")" && -z "$(real_dirs "$wt2")" ]] || fail "move: left $(real_dirs "$wt") $(real_dirs "$wt2")"
(cd "$wt" && cargo build -q) 2>"$dir/cargo" || fail "after the move: plain cargo: $(cat "$dir/cargo")"
mkdir -p "$dir/swift-elsewhere" && rm -rf "$wt2/apps/kanna/.build" && ln -s "$dir/swift-elsewhere" "$wt2/apps/kanna/.build"
(. "$scripts/env.sh" && kanna_targets "$wt2") 2>/dev/null
[[ "$(readlink "$wt2/apps/kanna/.build")" == "$dir/swift-elsewhere" && -d "$dir/swift-elsewhere" ]] || fail "a .build link elsewhere: kanna_targets moved or relinked it"
rm "$wt2/apps/kanna/.build"

mkdir -p "$repo/task-22222222/debug" && echo away >"$repo/task-22222222/debug/out"
targets sweep --dry-run || fail "sweep dry run: exit $?"
grep -q "Would remove .kanna-worktrees/task-22222222/target/" "$dir/said" || fail "sweep dry run: didn't list the ended task: $(cat "$dir/said")"
grep -q "task-11111111\|task-33333333" "$dir/said" && fail "sweep dry run: named a live task: $(cat "$dir/said")"
[[ -d "$old/target/debug" && -d "$repo/task-22222222" ]] || fail "sweep dry run: removed something"
targets sweep || fail "sweep: exit $?: $(cat "$dir/said")"
[[ ! -e "$old/target" && ! -e "$old/apps/kanna/.build" && ! -e "$repo/task-22222222" ]] || fail "sweep: left the ended task's build: $(ls -la "$old/target" "$old/apps/kanna" 2>&1)"
[[ -f "$repo/task-11111111/debug/libprobe.rlib" && -f "$repo/task-33333333/debug/libprobe.rlib" && -d "$studio" ]] || fail "sweep: removed a live task's build"

printf '#!/bin/sh\nexit 1\n' >"$dir/kanna"
mkdir -p "$old/target/debug"
targets sweep || fail "sweep without kanna: exit $?"
grep -q "removing no task's build output" "$dir/said" || fail "sweep without kanna: didn't say so: $(cat "$dir/said")"
[[ -d "$old/target/debug" ]] || fail "sweep without kanna: removed a task's build"

job="$(cd "$main" && "$scripts/targets.sh" mount-job show)"
printf '%s' "$job" | plutil -lint - >/dev/null || fail "mount job: not a plist"
[[ "$(printf '%s' "$job" | plutil -extract StartOnMount raw -o - -)" == true && "$(printf '%s' "$job" | plutil -extract ProgramArguments.1 raw -o - -)" == move ]] || fail "mount job: doesn't run move on a mount"

[[ "$failed" == 0 ]] && echo "targets: ok"
exit "$failed"
