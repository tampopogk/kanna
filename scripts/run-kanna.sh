#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
app="$repo_root/target/Kanna.app"
kanna="$app/Contents/Helpers/kanna"

case "${1:-}" in
  -h|--help)
    cat <<'USAGE'
usage: scripts/run-kanna.sh                 open this checkout's Kanna (target/Kanna.app)
       scripts/run-kanna.sh COMMAND [ARGS]  run this checkout's kanna CLI against it

The Kanna built here (scripts/build.sh) runs as its own app beside any other:
a dev build in a worktree is "Kanna Dev <worktree>", with its own instance.
KANNA_SOCKET, KANNA_STATE_DIR, KANNA_INSTANCE, KANNA_TERMINAL and KANNA_PANE are cleared
first, for the app as for the CLI (open hands the caller's environment to the app), so from
a terminal inside another Kanna this still opens and reaches this checkout's Kanna, not that one.
USAGE
    exit 0 ;;
esac
[[ -x "$kanna" && -d "$app" ]] || { echo "run-kanna: build first: scripts/build.sh" >&2; exit 1; }
own=(env -u KANNA_SOCKET -u KANNA_STATE_DIR -u KANNA_INSTANCE -u KANNA_TERMINAL -u KANNA_PANE -u KANNA_MUX)
if [[ $# -eq 0 ]]; then
  exec "${own[@]}" /usr/bin/open "$app"
fi
exec "${own[@]}" "$kanna" "$@"
