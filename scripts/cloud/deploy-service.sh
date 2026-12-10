#!/usr/bin/env bash
set -euo pipefail

usage() {
  cat <<'USAGE' >&2
usage: scripts/cloud/deploy-service.sh DEST [--address ADDR] [--channel production|staging|dev] [--dry-run]

Deploys Kanna Cloud's service (kanna-cloud serve, docs/specs/cloud-service.md) to DEST, an ssh
destination with passwordless sudo on a host set up with kanna-cloud setup-host (r720-1:
jeremyhale@172.16.0.11). It builds kanna-cloud and the Kanna tarball its VMs run for Linux, then on
DEST makes the kanna-cloud user and /var/lib/kanna-cloud, installs the binary, the mail script and
the tarball, writes /etc/kanna-cloud/serve.json the first time, installs and (re)starts the
kanna-cloud unit, and prints the KEY@ADDRESS:PORT to pin in crates/kanna-build/cloud.json.
ADDR is the address Macs reach the service at (default: DEST's host). Mail needs a Resend API
key in /etc/kanna-cloud/resend-key on DEST: this never writes it, only makes it root:kanna-cloud,
0640. --dry-run prints every
command, local and remote, and changes nothing.
USAGE
  exit 2
}

dest="" address="" channel=production dry=0
while [[ $# -gt 0 ]]; do
  case "$1" in
    --address) address="${2:-}"; shift 2 ;;
    --channel) channel="${2:-}"; shift 2 ;;
    --dry-run) dry=1; shift ;;
    -h|--help) usage ;;
    -*) usage ;;
    *) [[ -z "$dest" ]] || usage; dest="$1"; shift ;;
  esac
done
[[ -n "$dest" ]] || usage
case "$channel" in production|staging|dev) ;; *) usage ;; esac
[[ -n "$address" ]] || address="${dest#*@}"
[[ "$address" =~ ^[A-Za-z0-9.:-]+$ ]] || { echo "deploy-service: $address isn't a host or address" >&2; exit 2; }

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
out="$repo_root/target/release-linux"
port=7480
step() { echo "==> $*"; }
run() {
  if [[ "$dry" == 1 ]]; then
    printf '+'; printf ' %q' "$@"; printf '\n'
  else
    "$@"
  fi
}

remote_script() {
  cat <<SCRIPT
set -euo pipefail
staged="\$1"
id kanna-cloud >/dev/null 2>&1 || useradd --system --home-dir /var/lib/kanna-cloud --shell /usr/sbin/nologin kanna-cloud
install -d -o kanna-cloud -g kanna-cloud -m 0700 /var/lib/kanna-cloud /var/lib/kanna-cloud/vms
install -d -o root -g kanna-cloud -m 0750 /etc/kanna-cloud
install -d -m 0755 /usr/local/lib/kanna-cloud
printf 'kanna-cloud ALL=(root) NOPASSWD: ALL\n' > /etc/sudoers.d/kanna-cloud.new
chmod 0440 /etc/sudoers.d/kanna-cloud.new
visudo -cqf /etc/sudoers.d/kanna-cloud.new
mv /etc/sudoers.d/kanna-cloud.new /etc/sudoers.d/kanna-cloud
install -m 0755 "\$staged/kanna-cloud" /usr/local/bin/kanna-cloud
install -m 0755 "\$staged/mail-resend.sh" /usr/local/lib/kanna-cloud/mail-resend.sh
install -o kanna-cloud -g kanna-cloud -m 0600 "\$staged/kanna-linux.tar.gz" /var/lib/kanna-cloud/kanna-linux.tar.gz
if [[ ! -f /etc/kanna-cloud/serve.json ]]; then
  cat > /etc/kanna-cloud/serve.json <<'JSON'
{"port": $port, "address": "$address", "hosts": ["local"], "tarball": "/var/lib/kanna-cloud/kanna-linux.tar.gz", "agents": "claude,codex", "mail": "/usr/local/lib/kanna-cloud/mail-resend.sh"}
JSON
  chmod 0640 /etc/kanna-cloud/serve.json
  chgrp kanna-cloud /etc/kanna-cloud/serve.json
fi
if [[ -f /etc/kanna-cloud/resend-key ]]; then
  chown root:kanna-cloud /etc/kanna-cloud/resend-key
  chmod 0640 /etc/kanna-cloud/resend-key
else
  echo "deploy-service: no /etc/kanna-cloud/resend-key yet: codes can't be emailed until it's there" >&2
fi
cat > /etc/systemd/system/kanna-cloud.service <<'UNIT'
[Unit]
Description=Kanna Cloud's service
After=network-online.target incus.service
Wants=network-online.target

[Service]
User=kanna-cloud
Group=kanna-cloud
Environment=HOME=/var/lib/kanna-cloud
Environment=KANNA_CLOUD_RECORDS=/var/lib/kanna-cloud/vms
ExecStart=/usr/local/bin/kanna-cloud serve --config /etc/kanna-cloud/serve.json
Restart=on-failure
RestartSec=5

[Install]
WantedBy=multi-user.target
UNIT
if command -v ufw >/dev/null && ufw status | grep -q '^Status: active'; then ufw allow $port/udp comment 'Kanna Cloud service'; fi
systemctl daemon-reload
systemctl enable kanna-cloud >/dev/null
systemctl restart kanna-cloud
key="\$(sudo -u kanna-cloud env HOME=/var/lib/kanna-cloud KANNA_CLOUD_RECORDS=/var/lib/kanna-cloud/vms /usr/local/bin/kanna-cloud key)"
sleep 2
systemctl is-active --quiet kanna-cloud || { journalctl -u kanna-cloud -n 20 --no-pager >&2; exit 1; }
rm -rf "\$staged"
echo "\$key@$address:$port"
SCRIPT
}

step "Build kanna-cloud and Kanna's tarball for Linux ($channel)"
run "$repo_root/scripts/build-linux.sh" "$channel" --cloud --out "$out"
tarball="$(ls -t "$out"/Kanna*-linux-x86_64.tar.gz 2>/dev/null | head -1 || true)"
[[ "$dry" == 1 ]] && tarball="${tarball:-$out/Kanna-VERSION-linux-x86_64.tar.gz}"
[[ -n "$tarball" ]] || { echo "deploy-service: no tarball in $out" >&2; exit 1; }

staged="/tmp/kanna-cloud-deploy.$$"
step "Copy them to $dest"
run ssh -o BatchMode=yes "$dest" -- mkdir -m 0700 "$staged"
run scp -q "$out/kanna-cloud-linux-x86_64" "$dest:$staged/kanna-cloud"
run scp -q "$repo_root/scripts/cloud/mail-resend.sh" "$dest:$staged/mail-resend.sh"
run scp -q "$tarball" "$dest:$staged/kanna-linux.tar.gz"

step "Install and start the kanna-cloud unit on $dest"
if [[ "$dry" == 1 ]]; then
  echo "+ ssh -o BatchMode=yes $dest -- sudo bash -s $staged <<'REMOTE'"
  remote_script
  echo "REMOTE"
  echo "(dry run: nothing was changed)"
  exit 0
fi
pin="$(remote_script | ssh -o BatchMode=yes "$dest" -- sudo bash -s "$staged" | tail -1)"
echo
echo "Kanna Cloud serves at $pin"
echo "Pin it for a channel in crates/kanna-build/cloud.json, or for a dev build in ~/.kanna-v4/config.json as {\"cloud\": {\"service\": \"$pin\"}}."
