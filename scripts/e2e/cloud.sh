cloud_worker() {
  local port state
  port="$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')" || return 1
  state="$KANNA_STATE_DIR/worker"
  "$repo_root/scripts/cloud/dev-worker.sh" --port "$port" --state "$state" >>"$out/worker.log" 2>&1 &
  worker="http://127.0.0.1:$port"
  check wait_for 90 curl -sf -m 1 "$worker/" >/dev/null || { echo "the local Worker didn't start: $(tail -5 "$out/worker.log")"; return 1; }
  python3 - "$KANNA_AGENTS_HOME/.kanna-v4/config.json" "$worker" <<'PY'
import json, sys
path, url = sys.argv[1], sys.argv[2]
config = json.load(open(path))
config["cloud"] = {"service": url}
json.dump(config, open(path, "w"))
PY
}

cloud_browser() {
  local jar="$KANNA_STATE_DIR/browser-$1" code="$2" name="$3" page state
  page="$(curl -sf -c "$jar" -b "$jar" --data-urlencode "code=$code" "$worker/link")" || return 1
  grep -q "Is this your device" <<<"$page" || { echo "no device page: ${page:0:400}"; return 1; }
  state="$(grep -o 'name="state" value="[0-9a-f]*"' <<<"$page" | head -1 | grep -o '[0-9a-f]\{64\}')"
  page="$(curl -sf -c "$jar" -b "$jar" -L --data-urlencode "state=$state" --data-urlencode "name=$name" "$worker/link/test")" || return 1
  grep -q "Add this device" <<<"$page" || { echo "no confirm page: ${page:0:400}"; return 1; }
  curl -sf -c "$jar" -b "$jar" --data-urlencode "state=$state" "$worker/link/confirm" | grep -q "Added"
}

scenario cloud_join M4
cloud_join() {
  local worker
  start_daemon || return 1
  cloud_worker || return 1
  local before; before="$(kanna cloud)"
  [[ "$before" == "not on Kanna Cloud: kanna cloud join" ]] || { echo "cloud_join: before joining, kanna cloud said: $before"; return 1; }

  kanna cloud join --json >"$out/join.out" 2>&1 &
  local joining=$!
  check wait_for 20 grep -q '"code"' "$out/join.out" || { echo "cloud_join: no code: $(cat "$out/join.out")"; return 1; }
  local code; code="$(head -1 "$out/join.out" | field code)"
  [[ "$code" =~ ^[B-Z]{4}-[B-Z]{4}$ ]] || { echo "cloud_join: the code is \"$code\""; return 1; }
  check cloud_browser me "$code" jerome || return 1
  check wait_for 20 eval "! kill -0 $joining" || { echo "cloud_join: join didn't finish after the browser confirmed: $(cat "$out/join.out")"; return 1; }
  wait "$joining" || { echo "cloud_join: join failed: $(cat "$out/join.out")"; return 1; }
  grep -q '"joined"' "$out/join.out" || { echo "cloud_join: $(cat "$out/join.out")"; return 1; }

  local account; account="$(kanna cloud --json)"
  [[ "$(echo "$account" | field joined)" == True ]] || { echo "cloud_join: kanna cloud --json: $account"; return 1; }
  [[ "$(echo "$account" | field identities.0)" == "test:jerome" ]] || { echo "cloud_join: identities: $account"; return 1; }
  [[ "$(echo "$account" | field devices.0.key)" == "$(echo "$account" | field me)" ]] || { echo "cloud_join: this machine isn't the account's device: $account"; return 1; }
  kanna cloud | grep -q "(this one)" || { echo "cloud_join: kanna cloud: $(kanna cloud)"; return 1; }

  local again; again="$(kanna cloud join 2>&1)" && { echo "cloud_join: joining twice was let through: $again"; return 1; }
  grep -q "already on a Kanna Cloud account" <<<"$again" || { echo "cloud_join: joining twice said: $again"; return 1; }

  local left; left="$(kanna cloud leave)"
  [[ "$left" == "this machine has left Kanna Cloud" ]] || { echo "cloud_join: leave said: $left"; return 1; }
  [[ "$(kanna cloud)" == "not on Kanna Cloud: kanna cloud join" ]] || { echo "cloud_join: after leaving, kanna cloud said: $(kanna cloud)"; return 1; }
}

cloud_relay_binary() {
  local relay="$repo_root/target/iroh-relay/bin/iroh-relay"
  [[ -x "$relay" ]] || cargo install iroh-relay@1.4.1 --locked --features server --root "$repo_root/target/iroh-relay" >>"$out/iroh-relay-install.log" 2>&1 || { echo "couldn't build iroh-relay 1.4.1: $(tail -3 "$out/iroh-relay-install.log")"; return 1; }
  echo "$relay"
}

scenario cloud_relay M4
cloud_relay() {
  local worker relay port token
  relay="$(cloud_relay_binary)" || { echo "cloud_relay: $relay"; return 1; }
  start_daemon || return 1
  cloud_worker || return 1
  token="$(grep '^RELAY_TOKEN=' "$repo_root/cloud/worker/.dev.vars" | cut -d= -f2-)"
  [[ -n "$token" ]] || { echo "cloud_relay: no RELAY_TOKEN in cloud/worker/.dev.vars"; return 1; }
  port="$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')"
  (umask 077 && cat >"$KANNA_STATE_DIR/relay.toml" <<TOML
enable_relay = true
http_bind_addr = "127.0.0.1:$port"
enable_quic_addr_discovery = false
enable_metrics = false
access.http.url = "$worker/v1/relay/admit"
access.http.bearer_token = "$token"
TOML
)
  "$relay" --dev -c "$KANNA_STATE_DIR/relay.toml" >>"$out/relay.log" 2>&1 &
  check wait_for 20 curl -s -m 1 -o /dev/null "http://127.0.0.1:$port/" || { echo "cloud_relay: the relay didn't start: $(tail -3 "$out/relay.log")"; return 1; }

  kanna machine relay "http://127.0.0.1:$port" >/dev/null || { echo "cloud_relay line $LINENO"; return 1; }
  relayed() { kanna machine list | grep -q "relay http://127.0.0.1:$port/ ($1"; }
  check wait_for 20 relayed refused || { echo "cloud_relay: a machine on no account wasn't refused: $(kanna machine list | grep relay)"; return 1; }

  kanna cloud join --json >"$out/join.out" 2>&1 &
  local joining=$!
  check wait_for 20 grep -q '"code"' "$out/join.out" || { echo "cloud_relay: no code: $(cat "$out/join.out")"; return 1; }
  check cloud_browser me "$(head -1 "$out/join.out" | field code)" relay || return 1
  check wait_for 20 eval "! kill -0 $joining" || { echo "cloud_relay: join didn't finish: $(cat "$out/join.out")"; return 1; }
  check wait_for 60 relayed connected || { echo "cloud_relay: the relay didn't let the joined machine in: $(kanna machine list | grep relay)"; return 1; }
}

cloud_app_browser() {
  local jar="$KANNA_STATE_DIR/browser-app" page state back
  page="$(curl -sf -c "$jar" -b "$jar" "$1")" || { echo "no sign-in page"; return 1; }
  grep -q "Sign in to Kanna Cloud" <<<"$page" && ! grep -q "Is this your device" <<<"$page" || { echo "not the app's sign-in page: ${page:0:400}"; return 1; }
  state="$(grep -o 'name="state" value="[0-9a-f]*"' <<<"$page" | head -1 | grep -o '[0-9a-f]\{64\}')"
  back="$(curl -s -o /dev/null -w '%{redirect_url}' -c "$jar" -b "$jar" --data-urlencode "state=$state" --data-urlencode "name=$2" "$worker/link/test")"
  [[ "$back" == kanna-cloud://joined*\?proof=* ]] || { echo "the sign-in didn't come back to the app: $back"; return 1; }
  echo "${back#*proof=}"
}

scenario cloud_app M4
cloud_app() {
  local worker repo opened d
  repo="$(e2e_repo cloud)" || { echo "cloud_app line $LINENO"; return 1; }
  start_daemon || return 1
  cloud_worker || return 1
  start_app || return 1
  desk() { raw "{\"id\":1,\"cmd\":\"debug.desk\",\"args\":{\"window\":\"$2\"}}" | field "$1"; }
  page() { raw "{\"id\":1,\"cmd\":\"debug.click\",\"args\":{\"page\":\"$1\",\"window\":\"$d\"}}" >/dev/null; }
  opened="$(cd / && kanna "$repo")" && [[ "$opened" =~ ^opened\ (d[0-9]+) ]] || { echo "cloud_app line $LINENO: $opened"; return 1; }
  d="${BASH_REMATCH[1]}"
  page Machines
  check wait_for 15 eval '[[ "$(desk cloud.button "$d")" == "Sign In…" ]]' || { echo "cloud_app: the Machines page doesn't offer signing in: $(desk cloud "$d")"; return 1; }

  local started start proof finished
  started="$(raw '{"id":1,"cmd":"cloud","args":{"action":"join","app":true}}')"
  start="$(echo "$started" | field start)"
  [[ "$start" == "$worker/link/app?ticket="* && "$(echo "$started" | field callback)" == kanna-cloud ]] || { echo "cloud_app: join for the app: $started"; return 1; }
  proof="$(cloud_app_browser "$start" jerome)" || { echo "cloud_app: $proof"; return 1; }
  finished="$(raw "{\"id\":1,\"cmd\":\"cloud\",\"args\":{\"action\":\"finish\",\"proof\":\"$proof\"}}")"
  [[ "$(echo "$finished" | field status)" == joined ]] || { echo "cloud_app: finish: $finished"; return 1; }

  page Desk
  page Machines
  check wait_for 15 eval '[[ "$(desk cloud.button "$d")" == "Sign Out…" ]]' || { echo "cloud_app: the Machines page doesn't show the account: $(desk cloud "$d")"; return 1; }
  [[ "$(desk cloud.text "$d")" == "Signed in with test:jerome · "*" (this Mac)" ]] || { echo "cloud_app: $(desk cloud.text "$d")"; return 1; }
  sleep 0.5; snap "$d" cloud_app >/dev/null
}

cloud_stand_in() {
  ( . "$repo_root/scripts/cloud/node.sh" && node "$repo_root/cloud/worker/test/stand-in.ts" "$@" )
}

scenario cloud_passkey M4
cloud_passkey() {
  local worker passkey="$KANNA_STATE_DIR/passkey.json"
  start_daemon || return 1
  cloud_worker || return 1
  kanna cloud join --json >"$out/join.out" 2>&1 &
  local joining=$!
  check wait_for 20 grep -q '"code"' "$out/join.out" || { echo "cloud_passkey: no code: $(cat "$out/join.out")"; return 1; }
  check cloud_browser me "$(head -1 "$out/join.out" | field code)" dana || return 1
  check wait_for 20 eval "! kill -0 $joining" || { echo "cloud_passkey: join didn't finish: $(cat "$out/join.out")"; return 1; }
  local account; account="$(kanna cloud --json | field account)"

  local begun start made added
  begun="$(raw '{"id":1,"cmd":"cloud","args":{"action":"passkey_new"}}')"
  start="$(echo "$begun" | field start)" || { echo "cloud_passkey: passkey_new: $begun"; return 1; }
  [[ "$(echo "$begun" | field callback)" == kanna-cloud ]] || { echo "cloud_passkey: passkey_new: $begun"; return 1; }
  made="$(cloud_stand_in make "$passkey" "$start")" || { echo "cloud_passkey: the stand-in browser couldn't make a passkey: $made"; return 1; }
  added="$(python3 - "$account" "$made" <<'PY'
import json, sys
made = json.loads(sys.argv[2])
print(json.dumps({"id": 1, "cmd": "cloud", "args": {"action": "passkey_add", "account": sys.argv[1], "name": "e2e", **made}}))
PY
)"
  added="$(raw "$added")"
  [[ "$(echo "$added" | field ok)" == True ]] || { echo "cloud_passkey: passkey_add: $added"; return 1; }
  kanna cloud | grep -q "^1 passkey:" || { echo "cloud_passkey: kanna cloud doesn't list the passkey: $(kanna cloud)"; return 1; }

  local forged; forged="$(raw "$(python3 - "$account" "$made" <<'PY'
import json, sys
made = json.loads(sys.argv[2])
print(json.dumps({"id": 1, "cmd": "cloud", "args": {"action": "passkey_add", "account": sys.argv[1], "name": "again", **made, "r": "00" * 32}}))
PY
)")"
  [[ "$(echo "$forged" | field ok)" == False ]] || { echo "cloud_passkey: the daemon vouched for a passkey made for another challenge: $forged"; return 1; }

  local box; box="$(cloud_stand_in signin "$passkey" "$worker" box)" || { echo "cloud_passkey: the second device couldn't sign in: $box"; return 1; }
  [[ "$(echo "$box" | field account)" == "$account" ]] || { echo "cloud_passkey: the passkey signed into another account: $box"; return 1; }
  local listed; listed="$(kanna cloud --json)"
  python3 - "$listed" "$(echo "$box" | field key)" <<'PY' || { echo "cloud_passkey: the second device isn't on the account with its passkey proof: $listed"; return 1; }
import json, sys
account, key = json.loads(sys.argv[1]), sys.argv[2]
device = next(d for d in account["devices"] if d["key"] == key)
assert device["proof"]["type"] == "passkey" and device["proof"]["credential"] == account["passkeys"][0]["credential"]
PY

  kanna cloud passkey remove e2e >/dev/null || { echo "cloud_passkey: passkey remove failed: $(kanna cloud passkey remove e2e 2>&1)"; return 1; }
  kanna cloud | grep -q "passkey" && { echo "cloud_passkey: the removed passkey is still listed: $(kanna cloud)"; return 1; }
  local late; late="$(cloud_stand_in signin "$passkey" "$worker" late)"
  [[ "$(echo "$late" | field error)" == no_passkey ]] || { echo "cloud_passkey: a removed passkey still signs in: $late"; return 1; }
}
