#!/usr/bin/env bash
set -uo pipefail

scripts="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
setup_in="$(cd "${1:-.}" && git rev-parse --show-toplevel 2>/dev/null)" || exit 0
. "$scripts/env.sh"
. "$scripts/store.sh"
kanna_main_checkout "$setup_in" >/dev/null || exit 0
kanna_targets "$setup_in" || exit 0
setup_triple="$(kanna_host_triple)"
setup_vt="$(kanna_store_root "$setup_in")/ghostty-vt/$(kanna_ghostty_key "$setup_in" build-ghostty-vt.sh "$setup_triple")"
if [ -d "$setup_vt" ] && [ -z "${GHOSTTY_SOURCE_DIR:-}" ]; then kanna_store_use "$setup_vt" "$setup_in/target/ghostty-vt/$setup_triple"; fi
KANNA_SEED_BUILD=0 kanna_cargo_seed "$setup_in" "$setup_triple" "$(kanna_macos_target "$setup_in")"
exit 0
