#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
. "$repo_root/scripts/env.sh"

usage() { echo "usage: scripts/mac-profiles.sh [--dry-run]   (App IDs with Associated Domains for Kanna and Kanna Staging, and a Developer ID profile for each in $KANNA_MAC_PROFILES)" >&2; exit 2; }
dry_run=false
case "${1:-}" in
  --dry-run) dry_run=true ;;
  "") ;;
  *) usage ;;
esac

apps=("dev.kanna.app:Kanna" "dev.kanna.app.staging:Kanna Staging")
release_env="$HOME/.kanna/.env.release.local"
api="https://api.appstoreconnect.apple.com/v1"
fail() { echo "mac-profiles: $*" >&2; exit 1; }
env_value() { [[ -f "$release_env" ]] && sed -n "s/^$1=\"\{0,1\}\([^\"]*\)\"\{0,1\}[[:space:]]*$/\1/p" "$release_env" | tail -1; }

key_id="$(env_value ASC_KEY_ID || true)"
issuer="$(env_value ASC_ISSUER_ID || true)"
[[ -n "$key_id" ]] || fail "$release_env doesn't set ASC_KEY_ID: the App Store Connect API key's ID, as in ~/.appstoreconnect/private_keys/AuthKey_ID.p8"
[[ -n "$issuer" ]] || fail "$release_env doesn't set ASC_ISSUER_ID: the issuer ID on App Store Connect's Users and Access → Integrations"
key_path="$HOME/.appstoreconnect/private_keys/AuthKey_$key_id.p8"
[[ -f "$key_path" ]] || fail "the API key $key_path is missing"

identity="$(security find-identity -v -p codesigning | sed -n 's/^ *[0-9]*) \([0-9A-F]\{40\}\) "Developer ID Application: .*"$/\1/p' | head -1)"
[[ -n "$identity" ]] || fail "no \"Developer ID Application\" identity in the keychain: the profile is made for the certificate release.sh signs with"
serial="$(security find-certificate -a -c "Developer ID Application" -Z -p | awk -v h="$identity" '/^SHA-1 hash:/ { on = ($3 == h) } on && /BEGIN CERT/, on && /END CERT/' |
  openssl x509 -noout -serial | sed 's/^serial=//; s/^0*//' | tr a-f A-F)"
[[ -n "$serial" ]] || fail "can't read the serial number of the Developer ID certificate $identity"

b64url() { openssl base64 -A | tr '+/' '-_' | tr -d '='; }
token() {
  local now header claims signature r s
  now="$(date +%s)"
  header="$(printf '{"alg":"ES256","kid":"%s","typ":"JWT"}' "$key_id" | b64url)"
  claims="$(printf '{"iss":"%s","iat":%s,"exp":%s,"aud":"appstoreconnect-v1"}' "$issuer" "$now" "$((now + 600))" | b64url)"
  signature="$(printf '%s.%s' "$header" "$claims" | openssl dgst -sha256 -sign "$key_path" | openssl asn1parse -inform DER | sed -n 's/.*INTEGER *:\([0-9A-F]*\)$/\1/p')"
  r="$(sed -n 1p <<<"$signature" | sed 's/^\(00\)*//')" s="$(sed -n 2p <<<"$signature" | sed 's/^\(00\)*//')"
  [[ -n "$r" && -n "$s" ]] || fail "couldn't sign a token with $key_path"
  printf '%s.%s.%s' "$header" "$claims" "$(printf '%064s%064s' "$r" "$s" | tr ' ' 0 | xxd -r -p | b64url)"
}
jwt="$(token)"
call() {
  local method="$1" path="$2" body="${3:-}" out status
  out="$(mktemp "${TMPDIR:-/tmp}/mac-profiles.XXXXXX")"
  if [[ -n "$body" ]]; then
    status="$(curl -sS -o "$out" -w '%{http_code}' -X "$method" -H "Authorization: Bearer $jwt" -H "Content-Type: application/json" --data "$body" "$api$path")"
  else
    status="$(curl -sS -o "$out" -w '%{http_code}' -X "$method" -H "Authorization: Bearer $jwt" "$api$path")"
  fi
  if [[ "$status" != 2* ]]; then
    echo "mac-profiles: $method $path: HTTP $status: $(jq -r '[.errors[]? | .detail // .title] | join("; ")' "$out" 2>/dev/null || cat "$out")" >&2
    rm -f "$out"
    return 1
  fi
  cat "$out"
  rm -f "$out"
}

certificate="$(call GET "/certificates?filter%5BcertificateType%5D=DEVELOPER_ID_APPLICATION,DEVELOPER_ID_APPLICATION_G2&limit=200" |
  jq -r --arg serial "$serial" '.data[] | select((.attributes.serialNumber | ascii_upcase | ltrimstr("0")) == $serial) | .id' | head -1)"
[[ -n "$certificate" ]] || fail "App Store Connect has no Developer ID Application certificate with serial $serial, the one in this keychain"
echo "==> Developer ID certificate $serial"

mkdir -p "$KANNA_MAC_PROFILES"
for entry in "${apps[@]}"; do
  bundle="${entry%%:*}" name="${entry#*:}"
  echo "==> $bundle ($name)"
  id="$(call GET "/bundleIds?filter%5Bidentifier%5D=$bundle&limit=200" | jq -r --arg b "$bundle" '.data[] | select(.attributes.identifier == $b) | .id' | head -1)"
  if [[ -z "$id" ]]; then
    echo "    no App ID: making one"
    $dry_run && continue
    id="$(call POST /bundleIds "$(jq -nc --arg b "$bundle" --arg n "$name" '{data: {type: "bundleIds", attributes: {identifier: $b, name: $n, platform: "MAC_OS"}}}')" | jq -r .data.id)"
  else
    echo "    App ID $id: $(call GET "/bundleIds/$id" | jq -r .data.attributes.platform)"
  fi
  if call GET "/bundleIds/$id/bundleIdCapabilities" | jq -e '.data[] | select(.attributes.capabilityType == "ASSOCIATED_DOMAINS")' >/dev/null; then
    echo "    Associated Domains: on"
  else
    echo "    Associated Domains: turning on"
    $dry_run || call POST /bundleIdCapabilities "$(jq -nc --arg id "$id" '{data: {type: "bundleIdCapabilities", attributes: {capabilityType: "ASSOCIATED_DOMAINS"}, relationships: {bundleId: {data: {type: "bundleIds", id: $id}}}}}')" >/dev/null
  fi
  profile="$KANNA_MAC_PROFILES/$bundle.provisionprofile"
  if kanna_mac_profile "$bundle" "$identity" >/dev/null 2>&1; then
    echo "    $profile is good: keeping it"
    continue
  fi
  echo "    Developer ID profile: making one in $profile"
  $dry_run && continue
  made="$(call POST /profiles "$(jq -nc --arg n "$name Developer ID $(date -u +%Y%m%d%H%M%S)" --arg id "$id" --arg cert "$certificate" \
    '{data: {type: "profiles", attributes: {name: $n, profileType: "MAC_APP_DIRECT"}, relationships: {bundleId: {data: {type: "bundleIds", id: $id}}, certificates: {data: [{type: "certificates", id: $cert}]}}}}')")"
  jq -r .data.attributes.profileContent <<<"$made" | openssl base64 -d -A >"$profile.new"
  mv "$profile.new" "$profile"
  kanna_mac_profile "$bundle" "$identity" >/dev/null || fail "the profile App Store Connect made for $bundle doesn't pass release.sh's check"
  echo "    made, until $(jq -r .data.attributes.expirationDate <<<"$made")"
done
if $dry_run; then echo "==> dry run: nothing made in App Store Connect or $KANNA_MAC_PROFILES"; fi
