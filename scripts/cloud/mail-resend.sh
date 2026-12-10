#!/usr/bin/env bash
set -euo pipefail

to="${1:?usage: mail-resend.sh ADDRESS SUBJECT < BODY}"
subject="${2:?usage: mail-resend.sh ADDRESS SUBJECT < BODY}"
key_file="${KANNA_RESEND_KEY_FILE:-/etc/kanna-cloud/resend-key}"
from="${KANNA_MAIL_FROM:-Kanna Cloud <cloud@tampopomyoko.com>}"
fail() { echo "mail-resend: $*" >&2; exit 1; }

[[ -r "$key_file" ]] || fail "no Resend API key in $key_file"
key="$(tr -d '[:space:]' < "$key_file")"
[[ "$key" =~ ^re_[A-Za-z0-9_]+$ ]] || fail "$key_file doesn't hold a Resend API key (re_…)"

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
python3 -I -c 'import json, sys; print(json.dumps({"from": sys.argv[1], "to": [sys.argv[2]], "subject": sys.argv[3], "text": sys.stdin.read()}))' "$from" "$to" "$subject" > "$work/payload.json"
printf 'header = "Authorization: Bearer %s"\n' "$key" > "$work/curl.conf"
status="$(curl --config "$work/curl.conf" -sS --max-time 20 -o "$work/reply" -w '%{http_code}' \
  -H 'Content-Type: application/json' --data-binary "@$work/payload.json" https://api.resend.com/emails)" || fail "can't reach Resend"
[[ "$status" == 200 ]] || fail "Resend answered $status: $(head -c 300 "$work/reply")"
