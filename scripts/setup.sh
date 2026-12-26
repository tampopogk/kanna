#!/usr/bin/env bash
set -uo pipefail

scripts="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
worktree="$(cd "${1:-.}" && git rev-parse --show-toplevel 2>/dev/null)" || exit 0
. "$scripts/env.sh"
. "$scripts/store.sh"
kanna_main_checkout "$worktree" >/dev/null || exit 0
kanna_targets "$worktree" || exit 0
KANNA_SEED_BUILD=0 kanna_cargo_seed "$worktree" "$(kanna_host_triple)" "$(kanna_macos_target "$worktree")"
exit 0
