#!/usr/bin/env bash
set -euo pipefail

usage() {
	cat <<'EOF'
usage: scripts/cloud/deploy-relay.sh staging|production [--dry-run]

Installs Kanna's relay for a channel on the relay host (the e2-micro behind
relay.kanna.build) beside your own relay, with relay-setup.sh --admit: it asks the
channel's Worker about each key. It keeps the host's bearer token if there is one,
or makes one, and sets the same token as the Worker's RELAY_TOKEN, then opens the
relay's ports. Deploy the Worker first (deploy-worker.sh). Needs your gcloud and
Cloudflare logins.

  production  TCP 8445, UDP 7844, https://cloud.kanna.build
  staging     TCP 8446, UDP 7845, https://cloud-staging.kanna.build
  --dry-run   print what it would do; change nothing
EOF
}

channel=""
dry=0
while [ $# -gt 0 ]; do
	case "$1" in
		staging|production) channel="$1"; shift ;;
		--dry-run) dry=1; shift ;;
		-h|--help) usage; exit 0 ;;
		*) usage >&2; exit 2 ;;
	esac
done
[ -n "$channel" ] || { usage >&2; exit 2; }

project=kanna-build
zone=us-central1-a
instance=kanna-relay-vm
tag=kanna-relay
if [ "$channel" = production ]; then
	https=8445 quic=7844 worker=kanna-cloud service=https://cloud.kanna.build
else
	https=8446 quic=7845 worker=kanna-cloud-staging service=https://cloud-staging.kanna.build
fi
name="kanna-cloud-relay-$channel"
repo="$(cd "$(dirname "$0")/../.." && pwd)"

run() {
	if [ "$dry" = 1 ]; then
		printf '+'; printf ' %q' "$@"; printf '\n'
	else
		"$@"
	fi
}
on_host() {
	gcloud compute ssh "$instance" --project "$project" --zone "$zone" --command "$1"
}

if ! curl -sf -m 10 "$service/" | grep -q '"kanna-cloud"'; then
	echo "$service doesn't answer as Kanna Cloud: deploy-worker.sh $channel first" >&2
	[ "$dry" = 1 ] || exit 1
fi

cert="$(on_host "systemctl cat kanna-relay.service | sed -n 's/^LoadCredential=tls.crt://p'")"
key="$(on_host "systemctl cat kanna-relay.service | sed -n 's/^LoadCredential=tls.key://p'")"
[ -n "$cert" ] && [ -n "$key" ] || { echo "can't find your relay's certificate on $instance (kanna-relay.service)" >&2; exit 1; }

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
token="$(on_host "sudo cat /etc/$name/admit-token 2>/dev/null" || true)"
[ -n "$token" ] || token="$(openssl rand -hex 32)"
(umask 077 && printf '%s' "$token" >"$work/token")

run gcloud compute scp --project "$project" --zone "$zone" "$repo/scripts/machines/relay-setup.sh" "$work/token" "$instance:/tmp/"
run on_host "sudo bash /tmp/relay-setup.sh --cert $cert --key $key --https-port $https --quic-port $quic --name $name --admit $service/v1/relay/admit --admit-token-file /tmp/token; rm -f /tmp/token /tmp/relay-setup.sh"
if ! gcloud compute firewall-rules describe "$name" --project "$project" >/dev/null 2>&1; then
	run gcloud compute firewall-rules create "$name" --project "$project" --allow "tcp:$https,udp:$quic" --target-tags "$tag" --description "Kanna's relay, $channel"
fi

cd "$repo/cloud/worker"
. "$repo/scripts/cloud/node.sh"
if [ "$dry" = 1 ]; then
	echo "+ npx cf workers secrets update RELAY_TOKEN --worker $worker --mode $channel --type secret_text --text …"
else
	npx cf workers secrets update RELAY_TOKEN --worker "$worker" --mode "$channel" --type secret_text --text "$token" >/dev/null
fi
echo "Kanna's $channel relay: https://relay.kanna.build:$https, asking $service"
