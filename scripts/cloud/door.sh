#!/usr/bin/env bash
set -euo pipefail
exec </dev/null

what="${1:?usage: door.sh open|close INSTANCE}"
vm="${2:?usage: door.sh open|close INSTANCE}"
net=kcloud0
vm_port=7470
fail() { echo "door: $*" >&2; exit 1; }
[[ "$(id -u)" == 0 ]] || fail "run as root"
[[ "$vm" =~ ^kc-[0-9a-f]{8}$ ]] || fail "$vm isn't a Kanna Cloud instance (kc-XXXXXXXX)"

listen="$(ip -4 route get 1.1.1.1 | sed -n 's/.* src \([0-9.]*\).*/\1/p')"
[[ -n "$listen" ]] || fail "can't tell this host's address"
incus network forward show "$net" "$listen" >/dev/null 2>&1 || incus network forward create "$net" "$listen" >/dev/null

ports() {
  incus query "/1.0/networks/$net/forwards/$listen" | python3 -c '
import json, sys
for port in json.load(sys.stdin).get("ports") or []:
    print(port["listen_port"], port["target_address"], port["description"])'
}

case "$what" in
  open)
    ip=""
    for _ in $(seq 40); do
      ip="$(incus list "$vm" -c 4 -f csv | grep -oE '^[0-9.]+' || true)"
      [[ -n "$ip" ]] && break
      sleep 1
    done
    [[ -n "$ip" ]] || fail "$vm has no address"
    used="$(ports | awk '{ print $1 }')"
    for _ in $(seq 50); do
      port=$((20000 + RANDOM % 10000))
      grep -qx "$port" <<<"$used" || break
    done
    incus network forward port add "$net" "$listen" udp "$port" "$ip" "$vm_port" --description "$vm" >/dev/null
    echo "$listen:$port"
    ;;
  close)
    ports | awk -v vm="$vm" '$3 == vm { print $1 }' | while read -r port; do
      incus network forward port remove "$net" "$listen" udp "$port" >/dev/null
    done
    if ports | awk -v vm="$vm" '$3 == vm { found = 1 } END { exit !found }'; then fail "a door to $vm is left"; fi
    ;;
  *) fail "open or close, not $what" ;;
esac
