#!/usr/bin/env bash
set -euo pipefail

usage() {
	cat <<'EOF2'
usage: scripts/cloud/deploy-worker.sh staging|production [--dry-run]

Deploys Kanna Cloud's Worker to a channel: applies the D1 migrations to its database,
then cf deploy --mode CHANNEL, which makes the database the first time and attaches
the channel's custom domain (cloud-staging.kanna.build, cloud.kanna.build). It needs
your Cloudflare login (cf auth login). A new Worker starts with TEST_PROVIDER off, a
random RELAY_TOKEN that deploy-relay.sh replaces, and no GitHub secret; after that its
secrets are set apart from this, by deploy-relay.sh and by hand.

  --dry-run  build the Worker and check its config; change nothing on Cloudflare
EOF2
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

here="$(cd "$(dirname "$0")/../../cloud/worker" && pwd)"
. "$(dirname "$0")/node.sh"
cd "$here"
[ -x node_modules/.bin/cf ] || npm ci --no-audit --no-fund

database="kanna-cloud"
[ "$channel" = staging ] && database="kanna-cloud-staging"

npx vp test run
if [ "$dry" = 1 ]; then
	exec npx cf deploy --mode "$channel" --dry-run
fi
database_id() {
	npx cf d1 list 2>/dev/null | python3 -c '
import json, sys
listed = json.load(sys.stdin)
listed = listed if isinstance(listed, list) else listed.get("result", [])
print(next((d["uuid"] for d in listed if d.get("name") == sys.argv[1]), ""))' "$database"
}

id="$(database_id)"
if [ -n "$id" ]; then
	npx cf d1 migrations apply "$id" --mode "$channel"
	npx cf deploy --mode "$channel"
else
	first="$(mktemp -d)"
	trap 'rm -rf "$first"' EXIT
	(umask 077 && printf 'TEST_PROVIDER=off\nRELAY_TOKEN=%s\nGITHUB_CLIENT_SECRET=unset\n' "$(openssl rand -hex 32)" >"$first/secrets")
	npx cf deploy --mode "$channel" --provision --secrets-file "$first/secrets"
	id="$(database_id)"
	[ -n "$id" ] || { echo "deployed, but can't find the database $database to migrate" >&2; exit 1; }
	npx cf d1 migrations apply "$id" --mode "$channel"
fi
echo "Deployed kanna-cloud to $channel; https://$( [ "$channel" = staging ] && echo cloud-staging || echo cloud ).kanna.build/ should answer {\"service\":\"kanna-cloud\",…}"
