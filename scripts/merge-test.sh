#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
scripts="$repo_root/scripts"
. "$scripts/env.sh"
. "$scripts/store.sh"
kanna_targets "$repo_root" || exit 1
macos_target="$(kanna_macos_target "$repo_root")"
triple="$(kanna_host_triple)"
kanna_ghostty_vt "$repo_root" "$triple"
kanna_cargo_seed "$repo_root" "$triple" "$macos_target"
if [[ "$(basename "$repo_root")" == merge-queue ]]; then kanna_cargo_seed_ensure "$repo_root" "$triple" "$macos_target"; fi
kanna_cargo_stamp "$repo_root" "$macos_target" "$triple"
kanna_dev_version "$repo_root"
kanna_trim_build "$(kanna_rust_dir "$repo_root" "$triple")"
nextest="$(kanna_nextest "$repo_root")" || exit 1
status=0
"$nextest" nextest run --manifest-path "$repo_root/Cargo.toml" --workspace --no-fail-fast "$@" || status=$?
if [[ $# -eq 0 ]]; then
  cargo test --manifest-path "$repo_root/Cargo.toml" --workspace --doc --no-fail-fast || status=$?
fi
exit "$status"
