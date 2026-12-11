#!/usr/bin/env bash
set -euo pipefail

usage() {
  cat >&2 <<'EOF'
usage: sudo scripts/machines/relay-setup.sh --cert FILE --key FILE [--https-port 8444] [--quic-port 7843] [--new-token]
                                           [--name kanna-relay] [--admit URL --admit-token-file FILE]

Installs your own iroh-relay on a Linux server with a stable address, as the kanna-relay
systemd unit: iroh-relay 1.4.1 (checked by SHA-256), admitting only clients that present
its shared token (a 256-bit secret, made on the first run or with --new-token), TLS from the
certificate and key you name (re-read whenever the certificate changes), run as a dynamic
unprivileged user with no capabilities. It prints the token file's path; each of your
machines then runs, with a copy of that file:

  kanna machine relay https://HOST:HTTPS-PORT --token-file FILE

Open TCP HTTPS-PORT and UDP QUIC-PORT to the internet; nothing else.

--admit URL makes it Kanna's relay instead: no shared token; for each key that connects
it POSTs to URL (Kanna Cloud's /v1/relay/admit) with the bearer token in FILE, and lets the
key in on "200 true". --name runs it as another unit beside yours, e.g. kanna-cloud-relay.
EOF
  exit 2
}

cert="" key="" https=8444 quic=7843 fresh="" name=kanna-relay admit="" admit_token=""
while [[ $# -gt 0 ]]; do
  case "$1" in
    --cert) cert="$2"; shift ;;
    --key) key="$2"; shift ;;
    --https-port) https="$2"; shift ;;
    --quic-port) quic="$2"; shift ;;
    --new-token) fresh=1 ;;
    --name) name="$2"; shift ;;
    --admit) admit="$2"; shift ;;
    --admit-token-file) admit_token="$2"; shift ;;
    *) usage ;;
  esac
  shift
done
[[ -n "$cert" && -n "$key" && $EUID -eq 0 ]] || usage
[[ -r "$cert" && -r "$key" ]] || { echo "can't read $cert or $key" >&2; exit 1; }
[[ "$name" =~ ^[a-z][a-z0-9-]{0,40}$ ]] || usage
[[ -z "$admit" || ( "$admit" == https://* && -s "$admit_token" ) ]] || { echo "--admit needs an https:// URL and a non-empty --admit-token-file" >&2; exit 1; }
[[ -z "$admit_token" || -n "$admit" ]] || usage

version=1.4.1
sha256=eeceef0f06f04ad2644644cd80dd5733e64da46daf8a9f86d87a5ad5c13b06e4
[[ "$(uname -m)" == x86_64 ]] || { echo "this script installs the x86_64 build; get iroh-relay $version for $(uname -m) from https://github.com/n0-computer/iroh/releases" >&2; exit 1; }
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
curl -fsSL -o "$work/relay.tar.gz" "https://github.com/n0-computer/iroh/releases/download/v$version/iroh-relay-v$version-x86_64-unknown-linux-gnu.tar.gz"
echo "$sha256  $work/relay.tar.gz" | sha256sum -c --quiet
tar -xzf "$work/relay.tar.gz" -C "$work"
install -m 0755 -o root -g root "$(find "$work" -type f -name iroh-relay | head -1)" /usr/local/bin/kanna-iroh-relay

etc="/etc/$name"
install -d -m 0700 -o root -g root "$etc"
if [[ -n "$admit" ]]; then
  token="$etc/admit-token"
  (umask 077 && tr -d ' \n' <"$admit_token" >"$token")
  access="access.http.url = \"$admit\"
access.http.bearer_token = \"$(cat "$token")\""
else
  token="$etc/token"
  if [[ -n "$fresh" || ! -s "$token" ]]; then
    (umask 077 && head -c 32 /dev/urandom | od -An -tx1 | tr -d ' \n' >"$token")
  fi
  access="access.shared_token = [\"$(cat "$token")\"]"
fi
(umask 077 && cat >"$etc/relay.toml" <<EOF
enable_relay = true
http_bind_addr = "127.0.0.1:0"
enable_quic_addr_discovery = true
enable_metrics = false
$access

[tls]
https_bind_addr = "0.0.0.0:$https"
quic_bind_addr = "0.0.0.0:$quic"
cert_mode = "Manual"
manual_cert_path = "/run/credentials/$name.service/tls.crt"
manual_key_path = "/run/credentials/$name.service/tls.key"
EOF
)

cat >"/etc/systemd/system/$name.service" <<EOF
[Unit]
Description=iroh relay $name (Kanna)
After=network-online.target
Wants=network-online.target

[Service]
ExecStart=/usr/local/bin/kanna-iroh-relay --config-path \${CREDENTIALS_DIRECTORY}/relay.toml
LoadCredential=relay.toml:$etc/relay.toml
LoadCredential=tls.crt:$cert
LoadCredential=tls.key:$key
DynamicUser=yes
CapabilityBoundingSet=
AmbientCapabilities=
NoNewPrivileges=yes
ProtectSystem=strict
ProtectHome=yes
PrivateTmp=yes
PrivateDevices=yes
ProtectKernelTunables=yes
ProtectKernelModules=yes
ProtectKernelLogs=yes
ProtectControlGroups=yes
ProtectClock=yes
ProtectHostname=yes
ProtectProc=invisible
ProcSubset=pid
RestrictAddressFamilies=AF_INET AF_INET6 AF_UNIX AF_NETLINK
RestrictNamespaces=yes
RestrictRealtime=yes
RestrictSUIDSGID=yes
LockPersonality=yes
MemoryDenyWriteExecute=yes
SystemCallArchitectures=native
SystemCallFilter=@system-service
SystemCallFilter=~@privileged @resources
UMask=0077
MemoryMax=256M
TasksMax=256
LimitNOFILE=65536
Restart=on-failure
RestartSec=3

[Install]
WantedBy=multi-user.target
EOF

cat >"/etc/systemd/system/$name-cert.path" <<EOF
[Unit]
Description=Restart $name when its certificate is renewed

[Path]
PathChanged=$cert
Unit=$name-cert.service

[Install]
WantedBy=multi-user.target
EOF

cat >"/etc/systemd/system/$name-cert.service" <<EOF
[Unit]
Description=Restart $name for its renewed certificate

[Service]
Type=oneshot
ExecStart=/usr/bin/systemctl try-restart $name.service
EOF

systemctl daemon-reload
systemctl enable --now "$name-cert.path"
systemctl enable "$name.service"
systemctl restart "$name.service"
sleep 1
systemctl is-active --quiet "$name.service" || { journalctl -u "$name" --no-pager -n 30 >&2; exit 1; }
if [[ -n "$admit" ]]; then
  echo "$name is running on TCP $https and UDP $quic, admitting the keys $admit lets in"
else
  echo "$name is running on TCP $https and UDP $quic; its token is in $token"
fi
