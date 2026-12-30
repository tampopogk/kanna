#!/bin/sh
. "$(cd "$(dirname "$0")" && pwd -P)/env.sh"
. "$(cd "$(dirname "$0")" && pwd -P)/store.sh"

worktree="$(cd "${1:-${KANNA_WORKTREE:-.}}" && pwd -P)" || exit 0
root="$(kanna_targets_root "$worktree")"
[ -n "$root" ] || exit 0
kanna_targets "$worktree" || echo "==> Couldn't link target/ to $root: a build will try again" >&2
exit 0
