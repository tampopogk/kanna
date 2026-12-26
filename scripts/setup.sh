#!/usr/bin/env bash
set -uo pipefail

scripts="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
setup_in="$(cd "${1:-.}" && git rev-parse --show-toplevel 2>/dev/null)" || exit 0
. "$scripts/env.sh"
. "$scripts/store.sh"
kanna_main_checkout "$setup_in" >/dev/null || exit 0
kanna_targets "$setup_in" || exit 0
kanna_ghostty_vt "$setup_in" "$(kanna_host_triple)"
KANNA_SEED_BUILD=0 kanna_cargo_seed "$setup_in" "$(kanna_host_triple)" "$(kanna_macos_target "$setup_in")"
exit 0
