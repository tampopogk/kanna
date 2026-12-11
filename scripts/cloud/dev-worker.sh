#!/usr/bin/env bash
set -euo pipefail

usage() {
	cat <<'EOF'
usage: scripts/cloud/dev-worker.sh [--port PORT] [--reset]

Runs Kanna Cloud's Worker on this Mac with cf dev: a local D1 database and
Durable Objects under cloud/worker/.cloudflare/state, the test sign-in on, and
no Cloudflare account needed. Point a dev build at it with
  kanna config set cloud.service http://127.0.0.1:PORT
and open http://127.0.0.1:PORT/link in a browser to confirm a device's code.

  --port PORT  the port to listen on (default 8790)
  --reset      start from an empty database
EOF
}

port=8790
reset=0
while [ $# -gt 0 ]; do
	case "$1" in
		--port) port="$2"; shift 2 ;;
		--reset) reset=1; shift ;;
		-h|--help) usage; exit 0 ;;
		*) usage >&2; exit 2 ;;
	esac
done

here="$(cd "$(dirname "$0")/../../cloud/worker" && pwd)"
cd "$here"

if ! command -v node >/dev/null || ! node -e 'const [a,b]=process.versions.node.split(".").map(Number); process.exit((a===22&&b>=23)||(a===24&&b>=22)||(a===26&&b>=12)||a>26?0:1)'; then
	for nvm in "${NVM_DIR:-$HOME/.nvm}/nvm.sh" "$(brew --prefix nvm 2>/dev/null)/nvm.sh"; do
		if [ -s "$nvm" ]; then
			. "$nvm" >/dev/null
			nvm use 26 >/dev/null 2>&1 || true
			break
		fi
	done
fi
node -e 'const [a,b]=process.versions.node.split(".").map(Number); process.exit((a===22&&b>=23)||(a===24&&b>=22)||(a===26&&b>=12)||a>26?0:1)' || {
	echo "cf needs Node 22.23, 24.22 or 26.12 or newer; this is $(node -v 2>/dev/null || echo 'no node')" >&2
	exit 1
}

if [ ! -x node_modules/.bin/cf ]; then
	npm install --no-audit --no-fund
fi
if [ ! -f .dev.vars ]; then
	printf 'TEST_PROVIDER=on\nRELAY_TOKEN=dev-relay-token\nGITHUB_CLIENT_SECRET=\n' > .dev.vars
fi
if [ "$reset" = 1 ]; then
	rm -rf .cloudflare/state
fi
npx cf d1 migrations apply 00000000-0000-4000-8000-00000000c10d --local >/dev/null
exec npx cf dev --port "$port" --host 127.0.0.1
