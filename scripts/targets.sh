#!/usr/bin/env bash
set -uo pipefail

usage() {
  cat <<'USAGE'
What this Mac's builds hold on its own disk, and moving it to the targets root
(targets in the main checkout's build.local.json). Runs on the repo of the
current folder. Does nothing to a checkout while a build runs in it.

usage: scripts/targets.sh report
       scripts/targets.sh move [--dry-run]
       scripts/targets.sh sweep [--dry-run]
       scripts/targets.sh mount-job install|remove|show

  report     each checkout's size on this disk, its target/ and what of it
             belongs on the targets root, and whether its task has ended
  move       move every checkout's build folders that are on this disk back to
             the targets root, and the main checkout's target/_shared to
             ROOT/_shared; removes nothing that isn't on the volume after
  sweep      move, then remove the build output of worktrees whose task has
             ended (no longer on the Desk, the Shelf or in the merge queue):
             their target/ and ROOT/REPO/WORKTREE, as Done's teardown does
  --dry-run  print what it would do, and do nothing
  mount-job  a launchd agent that runs move whenever a volume is mounted
USAGE
}

scripts="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
. "$scripts/env.sh"
. "$scripts/store.sh"

say() { echo "==> $*"; }
human() { awk -v k="$1" 'BEGIN { split("K M G T", u); i = 1; while (k >= 1024 && i < 4) { k /= 1024; i++ } printf(k < 10 && i > 1 ? "%.1f%s" : "%d%s", k, u[i]) }'; }
kb() { du -skPx "$@" 2>/dev/null | awk '{ s += $1 } END { print s + 0 }'; }

checkout="$(pwd -P)"
main="$(kanna_main_checkout "$checkout")" || main="$(git -C "$checkout" rev-parse --show-toplevel 2>/dev/null)" || { echo "targets: $checkout isn't in a git repo" >&2; exit 1; }
main="$(cd "$main" && pwd -P)"
root="$(kanna_targets_root "$main")"
case "$root" in /*) ;; *) root="" ;; esac
mounted=""
if [[ -n "$root" ]] && ! kanna_targets_unmounted "$root" >/dev/null; then mounted=1; fi
repo="$root/$(basename "$main")"

checkouts() {
  git -C "$main" worktree list --porcelain 2>/dev/null | sed -n 's/^worktree //p' | while IFS= read -r wt; do
    [[ -d "$wt" ]] && (cd "$wt" && pwd -P)
  done
}

where() { if [[ "$1" == "$main" ]]; then echo "(main checkout)"; else echo "${1#"$main/"}"; fi; }

away() { if [[ "$1" == "$main" ]]; then echo "$repo/_main"; else echo "$repo/$(basename "$1")"; fi; }

live_tasks=""
tasks_known=""
read_tasks() {
  local json
  json="$(cd "$main" && "${KANNA_CLI:-kanna}" task list --json 2>/dev/null)" || return 0
  live_tasks="$(printf '%s' "$json" | python3 -I -c '
import json, sys
d = json.load(sys.stdin)
for k in ("tasks", "shelf", "merging"):
    for t in d.get(k) or []:
        i = t.get("task") or t.get("id") or ""
        if i.startswith("task-"): print(i)
' 2>/dev/null)" || return 0
  [[ -n "$live_tasks" ]] && tasks_known=1
}

task_of() {
  local name
  name="$(basename "$1")"
  [[ "$1" != "$main" ]] && [[ "$name" =~ ^task-[0-9a-f]{8}($|-) ]] && echo "${name:0:13}"
}

task_state() {
  local task
  task="$(task_of "$1")" || { echo "-"; return; }
  [[ -n "$tasks_known" ]] || { echo "?"; return; }
  if printf '%s\n' "$live_tasks" | grep -qxF "$task"; then echo live; else echo ended; fi
}

running=""
read_running() {
  local commands
  commands="$(ps -axww -o command= 2>/dev/null)" && [[ -n "$commands" ]] || return 1
  running="$(lsof -a -d cwd -c cargo -c rustc -c swift -c xcodebuild -c zig -c clang -c ld -Fn 2>/dev/null | sed -n 's/^n/cwd /p' || true)
$commands"
  return 0
}

busy() {
  local wt="$1" line
  printf '%s\n' "$running" | grep -F "$wt/target" | sed -e "s#$wt/target/[^/ ]*\.app##g" -e "s#$wt/target/e2e-[^/ ]*##g" | grep -qF "$wt/target" && return 0
  while IFS= read -r line; do
    case "$line" in
      "cwd $wt"|"cwd $wt/"*)
        line="${line#cwd }"
        case "$line" in "$wt/.kanna-worktrees"*|"$wt/.worktrees"*) continue ;; esac
        return 0 ;;
    esac
  done <<<"$running"
  return 1
}

strays() {
  local t="$1/target" name pair
  if [[ -d "$t" && ! -L "$t" ]]; then
    for name in $(ls -A "$t"); do
      [[ -d "$t/$name" && ! -L "$t/$name" ]] || continue
      kanna_target_local "$name" && continue
      case "$name" in *.moving|*.old) continue ;; esac
      echo "target/$name:$name"
    done
  fi
  for pair in $(kanna_build_dirs); do
    entry="$(kanna_build_dir "$1" "$pair")" || continue
    [[ -d "$entry" && ! -L "$entry" ]] && echo "$pair"
  done
  return 0
}

kept() {
  local t="$1/target" name
  [[ -d "$t" && ! -L "$t" ]] || return 0
  for name in $(ls -A "$t"); do
    [[ -L "$t/$name" ]] && continue
    if [[ -d "$t/$name" ]] && ! kanna_target_local "$name"; then
      case "$name" in *.moving|*.old) ;; *) continue ;; esac
    fi
    echo "$name"
  done
}

local_store() { [[ -n "$root" && -d "$main/target/_shared" && ! -L "$main/target/_shared" ]] && echo "$main/target/_shared"; }

store_entries() {
  local store="$1" entry
  for entry in "$store"/*/*; do
    [[ -d "$entry" && ! -L "$entry" ]] || continue
    case "$(basename "$(dirname "$entry")")" in sccache) continue ;; esac
    case "$(basename "$entry")" in *.lock|*.tmp-*) continue ;; esac
    [[ -d "$entry.lock" ]] && continue
    echo "$entry"
  done
}

relink() {
  local from="$1" to="$2" wt link
  while IFS= read -r wt; do
    [[ -d "$wt/target" ]] || continue
    find "$wt/target/" -maxdepth 2 -type l 2>/dev/null | while IFS= read -r link; do
      [[ "$(readlink "$link")" == "$from" ]] && ln -sfn "$to" "$link"
    done
  done <<<"$all"
}

move_store_entry() {
  local entry="$1" dest="$2" tmp
  if [[ ! -d "$dest" ]]; then
    mkdir -p "$(dirname "$dest")" || return 1
    tmp="$dest.tmp-$$"
    kanna_remove "$tmp"
    cp -R -p "$entry" "$tmp" && mv "$tmp" "$dest" || { kanna_remove "$tmp"; return 1; }
  fi
  relink "$entry" "$dest"
  kanna_remove "$entry"
}

dry=""
moved_kb=0
removed_kb=0

do_move() {
  local wt name size state store entry dest
  if [[ -z "$root" ]]; then say "targets isn't set in $(kanna_targets_config "$main"): builds stay in each checkout's target/, nothing to move"; return 0; fi
  if [[ -z "$mounted" ]]; then say "The volume $(kanna_targets_unmounted "$root") isn't mounted: nothing moves until it is"; return 0; fi
  while IFS= read -r wt; do
    state="$(task_state "$wt")"
    [[ "$state" == ended && -n "$sweeping" ]] && continue
    for pair in $(strays "$wt"); do
      path="${pair%%:*}" name="${pair#*:}" shown="$(where "$wt")/${pair%%:*}"
      size="$(kb "$wt/$path")"
      if [[ "$state" == ended ]]; then say "Leaving $shown ($(human "$size")): its task has ended, sweep removes it"; continue; fi
      if busy "$wt"; then say "Leaving $shown ($(human "$size")): a build is running there"; continue; fi
      moved_kb=$((moved_kb + size))
      if [[ -n "$dry" ]]; then say "Would move $shown ($(human "$size")) to $(away "$wt")/$name"; continue; fi
      kanna_target_link "$wt/$path" "$(away "$wt")/$name" "$root" </dev/null || { say "Couldn't move $shown"; failed=1; }
    done
  done <<<"$all"
  store="$(local_store)" || return 0
  if printf '%s\n' "$running" | grep -qF "$store"; then say "Leaving $store: a build is using it"; return 0; fi
  for entry in $(store_entries "$store"); do
    dest="$root/_shared/${entry#"$store/"}"
    size="$(kb "$entry")"
    moved_kb=$((moved_kb + size))
    if [[ -d "$dest" ]]; then what="remove ${entry#"$main/"} ($(human "$size")): the volume has it, so its links go to $dest"
    else what="move ${entry#"$main/"} ($(human "$size")) to $dest"; fi
    if [[ -n "$dry" ]]; then say "Would $what"; continue; fi
    say "Store: $what"
    move_store_entry "$entry" "$dest" || { say "Couldn't move $entry"; failed=1; }
  done
}

do_remove_ended() {
  local wt here gone
  [[ -n "$tasks_known" ]] || { say "Can't list this repo's tasks (${KANNA_CLI:-kanna} task list): removing no task's build output"; return 0; }
  while IFS= read -r wt; do
    [[ "$(task_state "$wt")" == ended ]] || continue
    [[ -e "$wt/target" || -L "$wt/target" || -n "$(strays "$wt")" ]] || continue
    if busy "$wt"; then say "Leaving ${wt#"$main/"}: its task has ended, but a build is running there"; continue; fi
    here="$(kb "$wt/target" $(for pair in $(kanna_build_dirs); do kanna_build_dir "$wt" "$pair"; done))"
    removed_kb=$((removed_kb + here))
    if [[ -n "$mounted" ]]; then
      gone="target/ and apps/kanna/.build ($(human "$here") on this disk) and $(away "$wt")"
      if [[ -n "$dry" ]]; then say "Would remove ${wt#"$main/"}/$gone"; continue; fi
      "$scripts/teardown.sh" "$wt" || { say "Couldn't remove ${wt#"$main/"}/target"; failed=1; }
    else
      if [[ -n "$dry" ]]; then say "Would remove the folders in ${wt#"$main/"}/target ($(human "$here")), keeping its links to the volume"; continue; fi
      say "Removing the folders in ${wt#"$main/"}/target, keeping its links to the volume"
      if [[ -d "$wt/target" && ! -L "$wt/target" ]]; then
        find "$wt/target" -mindepth 1 -maxdepth 1 ! -type l 2>/dev/null | while IFS= read -r entry; do kanna_remove "$entry"; done
      fi
      for pair in $(kanna_build_dirs); do
        entry="$(kanna_build_dir "$wt" "$pair")" || continue
        [[ -L "$entry" ]] || kanna_remove "$entry"
      done
    fi
  done <<<"$all"
  if [[ -n "$mounted" && -d "$main/target/_shared/sccache" ]] && ! ps -axo comm= 2>/dev/null | grep -q sccache; then
    here="$(kb "$main/target/_shared/sccache")"
    removed_kb=$((removed_kb + here))
    if [[ -n "$dry" ]]; then say "Would remove target/_shared/sccache ($(human "$here")): the compile cache of builds without the volume"
    else say "Removing target/_shared/sccache ($(human "$here"))"; kanna_remove "$main/target/_shared/sccache"; fi
  fi
}

do_report() {
  local wt name state whole here stray s t_whole=0 t_here=0 t_stray=0 t_ended=0 rows=""
  while IFS= read -r wt; do
    state="$(task_state "$wt")"
    if [[ "$wt" == "$main" ]]; then whole="$(du -skPx -I .kanna-worktrees -I .worktrees "$wt" 2>/dev/null | awk '{ print $1 + 0 }')"; else whole="$(kb "$wt")"; fi
    here=0; [[ -d "$wt/target" && ! -L "$wt/target" ]] && here="$(kb "$wt/target")"
    stray=0; for pair in $(strays "$wt"); do s="$(kb "$wt/${pair%%:*}")"; stray=$((stray + s)); done
    [[ "$wt" == "$main" ]] && [[ -n "$(local_store)" ]] && stray=$((stray + $(kb "$main/target/_shared")))
    t_whole=$((t_whole + whole)); t_here=$((t_here + here)); t_stray=$((t_stray + stray))
    [[ "$state" == ended ]] && t_ended=$((t_ended + $(kb "$wt/target" $(for pair in $(kanna_build_dirs); do kanna_build_dir "$wt" "$pair"; done))))
    note="$(strays "$wt" | sed -e 's/:.*//' -e 's#^target/##' | tr '\n' ' ')"
    rows="$rows$whole	$(human "$whole")	$(human "$here")	$(human "$stray")	$state	${wt#"$main/"}	$note
"
  done <<<"$all"
  printf '%-8s %-8s %-8s %-6s %s\n' "ON DISK" TARGET STRAY TASK CHECKOUT
  printf '%s' "$rows" | sort -t'	' -k1,1nr | while IFS='	' read -r _ a b c d e f; do
    [[ "$e" == "$main" ]] && e="(main checkout)"
    printf '%-8s %-8s %-8s %-6s %s%s\n' "$a" "$b" "$c" "$d" "$e" "${f:+  [${f% }]}"
  done
  echo
  echo "ON DISK: the checkout on this disk, sources included (the main checkout's without its worktrees)"
  echo "TARGET: its target/ on this disk (the app, e2e logs and what's stray; links don't count)"
  echo "        (apps/kanna/.build, SwiftPM's own folder for a plain swift build, counts as stray, not in TARGET)"
  echo "STRAY: build folders that belong on the targets root, [named]; move takes them there"
  echo "TASK: live (on the Desk, the Shelf or merging), ended (sweep removes its build output), - (not a task's), ? (kanna didn't answer)"
  echo
  say "$(echo "$all" | grep -c .) checkouts: $(human "$t_whole") on this disk, $(human "$t_here") of it in target/, $(human "$t_stray") stray, $(human "$t_ended") of it ended tasks' build output (sweep removes it)"
  if [[ -z "$root" ]]; then say "targets isn't set in $(kanna_targets_config "$main"): builds stay in target/"
  elif [[ -z "$mounted" ]]; then say "The volume $(kanna_targets_unmounted "$root") isn't mounted"; fi
}

job_label="build.kanna.targets.$(printf '%s' "$main" | shasum -a 256 | cut -c1-8)"
job_plist="$HOME/Library/LaunchAgents/$job_label.plist"

job_xml() {
  cat <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>$job_label</string>
  <key>ProgramArguments</key>
  <array><string>$main/scripts/targets.sh</string><string>move</string></array>
  <key>WorkingDirectory</key><string>$main</string>
  <key>EnvironmentVariables</key>
  <dict><key>PATH</key><string>$main/target/Kanna.app/Contents/Helpers:$HOME/.cargo/bin:/usr/local/bin:/opt/homebrew/bin:/usr/bin:/bin:/usr/sbin:/sbin</string></dict>
  <key>StartOnMount</key><true/>
  <key>LowPriorityIO</key><true/>
  <key>StandardOutPath</key><string>$HOME/Library/Logs/kanna-targets-move.log</string>
  <key>StandardErrorPath</key><string>$HOME/Library/Logs/kanna-targets-move.log</string>
</dict>
</plist>
PLIST
}

mount_job() {
  case "${1:-}" in
    show) job_xml ;;
    install)
      [[ -n "$root" ]] || { echo "targets: targets isn't set in $(kanna_targets_config "$main"): there's nothing to move back" >&2; exit 1; }
      mkdir -p "$(dirname "$job_plist")" && job_xml >"$job_plist" || exit 1
      launchctl bootout "gui/$(id -u)/$job_label" 2>/dev/null
      launchctl bootstrap "gui/$(id -u)" "$job_plist" || exit 1
      say "Installed $job_plist: each mount runs $main/scripts/targets.sh move, logging to ~/Library/Logs/kanna-targets-move.log" ;;
    remove)
      launchctl bootout "gui/$(id -u)/$job_label" 2>/dev/null
      rm -f "$job_plist"
      say "Removed $job_label" ;;
    *) usage >&2; exit 2 ;;
  esac
}

command="${1:-}"
[[ $# -gt 0 ]] && shift
for arg in "$@"; do
  case "$arg" in
    --dry-run) dry=1 ;;
    -h|--help) usage; exit 0 ;;
    *) [[ "$command" == mount-job ]] || { usage >&2; exit 2; } ;;
  esac
done

failed=0
sweeping=""
case "$command" in
  report) all="$(checkouts)"; read_tasks; do_report ;;
  move|sweep)
    all="$(checkouts)"
    read_tasks
    if ! read_running; then
      if [[ -z "$dry" ]]; then say "Can't list running processes (ps): moving and removing nothing, since a build may be running"; exit 1; fi
      say "Can't list running processes (ps): this list doesn't leave out checkouts with a build running"
    fi
    [[ "$command" == sweep ]] && sweeping=1
    lock=""
    if [[ -n "$mounted" && -z "$dry" ]]; then
      mkdir -p "$root/_shared" && lock="$root/_shared/.move.lock"
      kanna_lock_try "$lock" || { say "Another move is running (pid $(cat "$lock/pid" 2>/dev/null))"; exit 0; }
      trap 'kanna_lock_release "$lock"' EXIT
    fi
    [[ -n "$sweeping" ]] && do_remove_ended
    do_move
    if [[ -n "$dry" ]]; then say "Dry run: would move $(human "$moved_kb") to the targets root and remove $(human "$removed_kb") from this disk"
    elif [[ "$moved_kb" -gt 0 || "$removed_kb" -gt 0 ]]; then say "Moved $(human "$moved_kb"), removed $(human "$removed_kb")"; fi ;;
  mount-job) mount_job "$@" ;;
  -h|--help) usage ;;
  *) usage >&2; exit 2 ;;
esac
exit "$failed"
