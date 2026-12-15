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
  [[ "$back" == "$3"\?proof=* ]] || { echo "the sign-in didn't come back to $3: $back"; return 1; }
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

  raw "{\"id\":1,\"cmd\":\"debug.click\",\"args\":{\"cloud\":\"button\",\"window\":\"$d\"}}" >/dev/null
  check wait_for 15 eval '[[ "$(desk cloud.text "$d")" == "Code "*": confirm it in your browser." ]]' || { echo "cloud_app: Sign In shows no code: $(desk cloud "$d")"; return 1; }
  local code; code="$(desk cloud.text "$d" | grep -o '[B-Z]\{4\}-[B-Z]\{4\}')"
  [[ "$(desk cloud.page "$d")" == "$worker/link?code=$code" && "$(desk cloud.button "$d")" == Cancel ]] || { echo "cloud_app: while signing in, the page shows: $(desk cloud "$d")"; return 1; }
  raw "{\"id\":1,\"cmd\":\"debug.click\",\"args\":{\"cloud\":\"button\",\"window\":\"$d\"}}" >/dev/null
  check wait_for 15 eval '[[ "$(desk cloud.button "$d")" == "Sign In…" ]]' || { echo "cloud_app: Cancel left: $(desk cloud "$d")"; return 1; }
  cloud_browser cancelled "$code" jerome >/dev/null && { echo "cloud_app: a cancelled code was still confirmed"; return 1; }
  [[ "$(kanna cloud)" == "not on Kanna Cloud: kanna cloud join" ]] || { echo "cloud_app: after Cancel: $(kanna cloud)"; return 1; }
  raw "{\"id\":1,\"cmd\":\"debug.click\",\"args\":{\"cloud\":\"button\",\"window\":\"$d\"}}" >/dev/null
  check wait_for 15 eval '[[ "$(desk cloud.button "$d")" == Cancel ]]' || { echo "cloud_app: signing in again shows: $(desk cloud "$d")"; return 1; }
  code="$(desk cloud.text "$d" | grep -o '[B-Z]\{4\}-[B-Z]\{4\}')"
  sleep 0.5; snap "$d" cloud_app_code >/dev/null
  check cloud_browser me "$code" jerome || return 1
  check wait_for 20 eval '[[ "$(desk cloud.button "$d")" == "Sign Out…" ]]' || { echo "cloud_app: confirming in the browser didn't sign the app in: $(desk cloud "$d")"; return 1; }
  [[ "$(desk cloud.text "$d")" == "Signed in with test:jerome · "*" (this Mac)" ]] || { echo "cloud_app: $(desk cloud.text "$d")"; return 1; }
  [[ "$(desk cloud.second "$d")" == None ]] || { echo "cloud_app: a build with no native passkeys offers: $(desk cloud.second "$d")"; return 1; }
  kanna cloud leave >/dev/null || { echo "cloud_app line $LINENO"; return 1; }

  local started start proof finished
  started="$(raw '{"id":1,"cmd":"cloud","args":{"action":"join","app":true}}')"
  [[ "$(echo "$started" | field callback)" == kanna-cloud ]] || { echo "cloud_app: join for an app with no associated domains: $started"; return 1; }
  started="$(raw '{"id":1,"cmd":"cloud","args":{"action":"join","app":true,"callback":"https"}}')"
  start="$(echo "$started" | field start)"
  [[ "$start" == "$worker/link/app?ticket="* && "$(echo "$started" | field callback)" == "$worker/link/back" ]] || { echo "cloud_app: join for the app: $started"; return 1; }
  proof="$(cloud_app_browser "$start" jerome "$worker/link/back")" || { echo "cloud_app: $proof"; return 1; }
  finished="$(raw "{\"id\":1,\"cmd\":\"cloud\",\"args\":{\"action\":\"finish\",\"proof\":\"$proof\"}}")"
  [[ "$(echo "$finished" | field status)" == joined ]] || { echo "cloud_app: finish: $finished"; return 1; }

  page Desk
  page Machines
  check wait_for 15 eval '[[ "$(desk cloud.button "$d")" == "Sign Out…" ]]' || { echo "cloud_app: the Machines page doesn't show the account: $(desk cloud "$d")"; return 1; }
  [[ "$(desk cloud.text "$d")" == "Signed in with test:jerome · "*" (this Mac)" ]] || { echo "cloud_app: $(desk cloud.text "$d")"; return 1; }
  sleep 0.5; snap "$d" cloud_app >/dev/null
}

cloud_on() {
  [[ "$1" == here ]] && { shift; kanna "$@"; return; }
  local d="$KANNA_STATE_DIR/machine-$1"; shift; KANNA_SOCKET="$d/kanna.sock" KANNA_STATE_DIR="$d/state" "$bin/kanna" "$@"
}

cloud_daemon() {
  local d="$KANNA_STATE_DIR/machine-$1"
  mkdir -p "$d/state" && chmod 700 "$d"
  KANNA_SOCKET="$d/kanna.sock" KANNA_STATE_DIR="$d/state" KANNA_KEEPER="$bin/kanna-keeper" "$bin/kanna-daemon" >>"$out/daemon-$1.log" 2>&1 &
  wait_for 5 test -S "$d/kanna.sock" || { echo "the daemon $1 didn't open its socket"; return 1; }
  cloud_on "$1" machine name "$1" >/dev/null
}

cloud_sign_in() {
  local machine="$1" who="$2" joining code
  cloud_on "$machine" cloud join --json >"$out/join-$machine.out" 2>&1 &
  joining=$!
  check wait_for 20 grep -q '"code"' "$out/join-$machine.out" || { echo "$machine: no code: $(cat "$out/join-$machine.out")"; return 1; }
  code="$(head -1 "$out/join-$machine.out" | field code)"
  check cloud_browser "$machine" "$code" "$who" || return 1
  check wait_for 20 eval "! kill -0 $joining" || { echo "$machine: join didn't finish: $(cat "$out/join-$machine.out")"; return 1; }
  wait "$joining" && grep -q '"joined"' "$out/join-$machine.out" || { echo "$machine: join failed: $(cat "$out/join-$machine.out")"; return 1; }
}

cloud_lists() { cloud_on "$1" machine list --json | python3 -c 'import json, sys
peers = json.load(sys.stdin)["peers"]
print(" ".join(sorted(p["name"] for p in peers if not p["me"] and p["trusted"] and not p["revoked"])))'; }

cloud_three() {
  export KANNA_MACHINE_MDNS=0 KANNA_MACHINE_PORT=0
  cloud_worker || return 1
  local name
  for name in "$@"; do cloud_daemon "$name" || return 1; done
}

scenario cloud_pairs M4
cloud_pairs() {
  local worker phone_dir="$KANNA_STATE_DIR/phone"
  cloud_three mbp vm || return 1
  [[ "$(cloud_lists mbp)" == "" ]] || { echo "cloud_pairs: mbp knows machines before signing in: $(cloud_lists mbp)"; return 1; }
  cloud_sign_in mbp jerome || return 1
  cloud_sign_in vm jerome || return 1
  check wait_for 20 eval '[[ "$(cloud_lists vm)" == mbp ]]' || { echo "cloud_pairs: vm doesn't list mbp: $(cloud_on vm machine list)"; return 1; }
  cloud_on mbp cloud >/dev/null
  check wait_for 20 eval '[[ "$(cloud_lists mbp)" == vm ]]' || { echo "cloud_pairs: mbp doesn't list vm: $(cloud_on mbp machine list)"; return 1; }
  [[ "$(cloud_on mbp machine list --json | field log)" == None ]] || { echo "cloud_pairs: signing in wrote a peer log: $(cloud_on mbp machine list --json)"; return 1; }
  local there; there="$(cloud_on mbp --host vm machine --json | field name)"
  [[ "$there" == vm ]] || { echo "cloud_pairs: kanna --host vm on mbp: $there"; return 1; }

  phone signin "$worker" jerome >"$out/phone-signin.out" || { echo "cloud_pairs: the phone didn't sign in: $(cat "$out/phone-signin.out")"; return 1; }
  cloud_on mbp cloud >/dev/null; cloud_on vm cloud >/dev/null
  local hello; hello="$(phone hello)" || { echo "cloud_pairs: the phone's hello: $hello"; return 1; }
  [[ "$(echo "$hello" | python3 -c 'import json, sys; print(" ".join(sorted(m["name"] for m in json.load(sys.stdin)["machines"])))')" == "mbp vm" ]] || { echo "cloud_pairs: the phone's machines: $hello"; return 1; }
  cloud_on mbp machine list | grep -q "^phones:" && cloud_on mbp machine list | grep -A3 "^phones:" | grep -q "iphone-" || { echo "cloud_pairs: mbp doesn't list the phone: $(cloud_on mbp machine list)"; return 1; }
}

cloud_worker_db() {
  local db; db="$(find "$KANNA_STATE_DIR/worker" -name '*.sqlite' -path '*d1*' ! -name 'metadata.sqlite' | head -1)"
  [[ -n "$db" ]] || { echo "no Worker database under $KANNA_STATE_DIR/worker"; return 1; }
  sqlite3 "$db" "$1"
}

scenario cloud_pairs_forged M4
cloud_pairs_forged() {
  local worker
  cloud_three mbp vm || return 1
  cloud_sign_in mbp jerome || return 1
  cloud_sign_in vm mallory || return 1
  local vm_key; vm_key="$(cloud_on vm machine --json | field key)"
  local ours; ours="$(cloud_worker_db "SELECT account FROM devices WHERE key = '$(cloud_on mbp machine --json | field key)'")"
  cloud_worker_db "UPDATE devices SET account = '$ours' WHERE key = '$vm_key'" || return 1
  cloud_on mbp cloud --json >"$out/forged.json"
  grep -q "$vm_key" "$out/forged.json" || { echo "cloud_pairs_forged: the Worker didn't list the moved device: $(cat "$out/forged.json")"; return 1; }
  sleep 1
  [[ "$(cloud_lists mbp)" == "" ]] || { echo "cloud_pairs_forged: mbp let in a device signed in to another account: $(cloud_on mbp machine list)"; return 1; }
  cloud_on mbp cloud | grep -q "vm.*can't be checked" || { echo "cloud_pairs_forged: kanna cloud doesn't say vm can't be checked: $(cloud_on mbp cloud)"; return 1; }

  local mbp_proof; mbp_proof="$(cloud_worker_db "SELECT proof FROM devices WHERE key = '$(cloud_on mbp machine --json | field key)'")"
  cloud_worker_db "UPDATE devices SET proof = '$(sed "s/'/''/g" <<<"$mbp_proof")' WHERE key = '$vm_key'" || return 1
  cloud_on mbp cloud >/dev/null
  sleep 1
  [[ "$(cloud_lists mbp)" == "" ]] || { echo "cloud_pairs_forged: mbp let in a device on another device's proof: $(cloud_on mbp machine list)"; return 1; }
}

scenario cloud_pairs_apart M4
cloud_pairs_apart() {
  local worker
  cloud_three mbp vm other || return 1
  cloud_sign_in mbp jerome || return 1
  cloud_sign_in vm jerome || return 1
  cloud_sign_in other someone || return 1
  cloud_on mbp cloud >/dev/null; cloud_on other cloud >/dev/null
  check wait_for 20 eval '[[ "$(cloud_lists mbp)" == vm ]]' || { echo "cloud_pairs_apart: mbp: $(cloud_on mbp machine list)"; return 1; }
  [[ "$(cloud_lists other)" == "" ]] || { echo "cloud_pairs_apart: another account's machine lists: $(cloud_lists other)"; return 1; }
  local mbp_key; mbp_key="$(cloud_on mbp machine --json | field key)"
  cloud_on other machine addr "$mbp_key" "127.0.0.1:$(cloud_on mbp machine --json | field port)" >/dev/null || { echo "cloud_pairs_apart line $LINENO"; return 1; }
  local refused; refused="$(cloud_on other --host "$mbp_key" machine --json 2>&1)" && { echo "cloud_pairs_apart: another account reached mbp: $refused"; return 1; }
  grep -q unpaired <<<"$refused" || { echo "cloud_pairs_apart: mbp refused another account's machine with: $refused"; return 1; }
}

scenario cloud_pairs_remove M4
cloud_pairs_remove() {
  local worker
  cloud_three mbp vm || return 1
  cloud_sign_in mbp jerome || return 1
  cloud_sign_in vm jerome || return 1
  cloud_on mbp cloud >/dev/null
  check wait_for 20 eval '[[ "$(cloud_lists mbp)" == vm && "$(cloud_lists vm)" == mbp ]]' || { echo "cloud_pairs_remove: not paired: $(cloud_lists mbp) / $(cloud_lists vm)"; return 1; }
  cloud_on mbp --host vm machine --json >/dev/null || { echo "cloud_pairs_remove: --host vm before removing"; return 1; }
  local vm_key; vm_key="$(cloud_on vm machine --json | field key)"
  local proof; proof="$(cloud_worker_db "SELECT proof FROM devices WHERE key = '$vm_key'")"
  local said; said="$(cloud_on mbp cloud remove vm)"
  [[ "$said" == "vm is off your Kanna Cloud account; your machines drop it now" ]] || { echo "cloud_pairs_remove: kanna cloud remove said: $said"; return 1; }
  [[ "$(cloud_lists mbp)" == "" ]] || { echo "cloud_pairs_remove: mbp still lists vm: $(cloud_on mbp machine list)"; return 1; }
  local refused; refused="$(cloud_on mbp --host vm machine --json 2>&1)" && { echo "cloud_pairs_remove: --host vm still works: $refused"; return 1; }
  check wait_for 20 eval '[[ "$(cloud_lists vm)" == "" ]]' || { echo "cloud_pairs_remove: vm still lists mbp: $(cloud_on vm machine list)"; return 1; }

  local account; account="$(cloud_worker_db "SELECT account FROM devices WHERE key = '$(cloud_on mbp machine --json | field key)'")"
  cloud_worker_db "INSERT INTO devices (key, account, name, kind, approved_by, since, proof) VALUES ('$vm_key', '$account', 'vm', 'mac', 'test:jerome', 0, '$(sed "s/'/''/g" <<<"$proof")')" || return 1
  cloud_on mbp cloud --json | grep -q "$vm_key" || { echo "cloud_pairs_remove: the Worker didn't relist vm"; return 1; }
  sleep 1
  [[ "$(cloud_lists mbp)" == "" ]] || { echo "cloud_pairs_remove: relisting vm on its old proof brought it back: $(cloud_on mbp machine list)"; return 1; }
  cloud_worker_db "DELETE FROM removals" || return 1
  cloud_on mbp cloud >/dev/null
  sleep 1
  [[ "$(cloud_lists mbp)" == "" ]] || { echo "cloud_pairs_remove: the Worker forgetting the removal brought vm back: $(cloud_on mbp machine list)"; return 1; }
  cloud_worker_db "DELETE FROM devices WHERE key = '$vm_key'" || return 1

  sleep 1
  cloud_sign_in vm jerome || return 1
  cloud_on mbp cloud >/dev/null
  check wait_for 20 eval '[[ "$(cloud_lists mbp)" == vm ]]' || { echo "cloud_pairs_remove: signing in again didn't bring vm back: $(cloud_on mbp machine list)"; return 1; }
}

scenario cloud_pairs_page M4
cloud_pairs_page() {
  local worker repo opened d
  export KANNA_MACHINE_MDNS=0 KANNA_MACHINE_PORT=0
  repo="$(e2e_repo cloud)" || { echo "cloud_pairs_page line $LINENO"; return 1; }
  start_daemon || return 1
  cloud_worker || return 1
  cloud_daemon vm || return 1
  cloud_daemon box || return 1
  kanna machine name mbp >/dev/null
  start_app || return 1
  desk() { raw "{\"id\":1,\"cmd\":\"debug.desk\",\"args\":{\"window\":\"$2\"}}" | field "$1"; }
  page() { raw "{\"id\":1,\"cmd\":\"debug.click\",\"args\":{\"page\":\"$1\",\"window\":\"$d\"}}" >/dev/null; }
  opened="$(cd / && kanna "$repo")" && [[ "$opened" =~ ^opened\ (d[0-9]+) ]] || { echo "cloud_pairs_page line $LINENO: $opened"; return 1; }
  d="${BASH_REMATCH[1]}"
  cloud_sign_in here jerome || return 1
  cloud_sign_in vm jerome || return 1
  page Desk; page Machines
  check wait_for 20 eval '[[ "$(desk cloud.devices "$d")" == *"vm"* ]]' || { echo "cloud_pairs_page: the Machines page doesn't list vm: $(desk cloud "$d")"; return 1; }
  [[ "$(desk cloud.notice "$d")" == None ]] || { echo "cloud_pairs_page: a notice on first look: $(desk cloud "$d")"; return 1; }
  vm_path() { desk machines "$d" | python3 -c 'import json, sys; print(next((m["path"] for m in json.load(sys.stdin) if m["name"] == "vm"), "absent"))'; }
  check wait_for 30 eval '[[ "$(vm_path)" != absent && "$(vm_path)" != Offline ]]' || { echo "cloud_pairs_page: this Mac's app doesn't reach vm: $(vm_path) $(raw '{"id":1,"cmd":"debug.machines"}')"; return 1; }
  cloud_sign_in box jerome || return 1
  page Desk; page Machines
  check wait_for 20 eval '[[ "$(desk cloud.notice "$d")" == box ]]' || { echo "cloud_pairs_page: no notice of box joining: $(desk cloud "$d")"; return 1; }
  sleep 0.5; snap "$d" cloud_pairs_page >/dev/null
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
  local begun start made added
  begun="$(raw '{"id":1,"cmd":"cloud","args":{"action":"passkey_new"}}')"
  start="$(echo "$begun" | field start)" || { echo "cloud_passkey: passkey_new: $begun"; return 1; }
  [[ "$(echo "$begun" | field callback)" == kanna-cloud ]] || { echo "cloud_passkey: passkey_new: $begun"; return 1; }
  made="$(cloud_stand_in make "$passkey" "$start")" || { echo "cloud_passkey: the stand-in browser couldn't make a passkey: $made"; return 1; }
  added="$(python3 - "$made" <<'PY'
import json, sys
made = json.loads(sys.argv[1])
link = {k[5:]: v for k, v in made.items() if k.startswith("link_")}
print(json.dumps({"id": 1, "cmd": "cloud", "args": {"action": "passkey_add", "name": "e2e", "r": made["r"], "clientDataJSON": made["clientDataJSON"], "attestationObject": made["attestationObject"], "at": made["at"], "link": link}}))
PY
)"
  added="$(raw "$added")"
  [[ "$(echo "$added" | field ok)" == True ]] || { echo "cloud_passkey: passkey_add: $added"; return 1; }
  kanna cloud | grep -q "^1 passkey:" || { echo "cloud_passkey: kanna cloud doesn't list the passkey: $(kanna cloud)"; return 1; }

  local box; box="$(cloud_stand_in signin "$passkey" "$worker" box)" || { echo "cloud_passkey: the second device couldn't sign in: $box"; return 1; }
  [[ "$(echo "$box" | field account)" == "$(kanna cloud --json | field account)" ]] || { echo "cloud_passkey: the passkey signed into another account: $box"; return 1; }
  checked() { kanna cloud --json | python3 -c 'import json, sys
account, key = json.load(sys.stdin), sys.argv[1]
device = next(d for d in account["devices"] if d["key"] == key)
sys.exit(0 if device.get("checked") == (sys.argv[2] == "yes") else 1)' "$1" "$2"; }
  local boxkey; boxkey="$(echo "$box" | field key)"
  check wait_for 20 checked "$boxkey" yes || { echo "cloud_passkey: this machine didn't check the device that signed in with the passkey: $(kanna cloud --json)"; return 1; }
  kanna cloud passkey remove e2e >/dev/null || { echo "cloud_passkey: passkey remove failed: $(kanna cloud passkey remove e2e 2>&1)"; return 1; }
  kanna cloud | grep -q "^[0-9]* passkeys*:" && { echo "cloud_passkey: the removed passkey is still listed: $(kanna cloud)"; return 1; }
  check wait_for 20 checked "$boxkey" no || { echo "cloud_passkey: a device whose passkey was removed is still checked: $(kanna cloud --json)"; return 1; }
  local late; late="$(cloud_stand_in signin "$passkey" "$worker" late)"
  [[ "$(echo "$late" | field error)" == no_passkey ]] || { echo "cloud_passkey: a removed passkey still signs in: $late"; return 1; }
}

scenario cloud_app_passkey M4
cloud_app_passkey() {
  local worker repo opened d passkey="$KANNA_STATE_DIR/passkey.json" stand_in="$KANNA_STATE_DIR/passkey-stand-in"
  repo="$(e2e_repo cloud)" || { echo "cloud_app_passkey line $LINENO"; return 1; }
  start_daemon || return 1
  cloud_worker || return 1
  cat >"$stand_in" <<SH
#!/bin/bash
. "$repo_root/scripts/cloud/node.sh" && exec node "$repo_root/cloud/worker/test/stand-in.ts" authenticator "$passkey" "$worker" "\$1"
SH
  chmod +x "$stand_in"
  export KANNA_PASSKEY_STAND_IN="$stand_in"
  start_app || return 1
  desk() { raw "{\"id\":1,\"cmd\":\"debug.desk\",\"args\":{\"window\":\"$2\"}}" | field "$1"; }
  page() { raw "{\"id\":1,\"cmd\":\"debug.click\",\"args\":{\"page\":\"$1\",\"window\":\"$d\"}}" >/dev/null; }
  press() { raw "{\"id\":1,\"cmd\":\"debug.click\",\"args\":{\"cloud\":\"$1\",\"window\":\"$d\"}}" >/dev/null; }
  passkeys() { kanna cloud --json | python3 -c 'import json, sys; print(len([p for p in json.load(sys.stdin).get("passkeys", []) if p.get("removed") is None]))'; }
  opened="$(cd / && kanna "$repo")" && [[ "$opened" =~ ^opened\ (d[0-9]+) ]] || { echo "cloud_app_passkey line $LINENO: $opened"; return 1; }
  d="${BASH_REMATCH[1]}"
  page Machines
  check wait_for 15 eval '[[ "$(desk cloud.second "$d")" == "Sign In with a Passkey…" ]]' || { echo "cloud_app_passkey: the Machines page doesn't offer a passkey: $(desk cloud "$d")"; return 1; }
  [[ "$(desk cloud.button "$d")" == "Sign In with Apple…" && "$(desk cloud.third "$d")" == "No Kanna passkey yet?"* ]] || { echo "cloud_app_passkey: signed out, the page shows: $(desk cloud "$d")"; return 1; }

  sleep 0.5; snap "$d" cloud_app_passkey_signed_out >/dev/null
  press second
  sleep 2
  [[ "$(kanna cloud)" == "not on Kanna Cloud: kanna cloud join" && "$(desk cloud.second "$d")" == "Sign In with a Passkey…" ]] || { echo "cloud_app_passkey: with no passkey to sign with, the page shows: $(desk cloud "$d")"; return 1; }

  press third
  check wait_for 20 eval '[[ "$(desk cloud.button "$d")" == "Sign Out…" ]]' || { echo "cloud_app_passkey: a new account by passkey didn't sign this Mac in: $(desk cloud "$d") $(tail -3 "$out/app.log")"; return 1; }
  [[ "$(desk cloud.text "$d")" == "Signed in with a passkey · "*" (this Mac)" ]] || { echo "cloud_app_passkey: $(desk cloud.text "$d")"; return 1; }
  [[ "$(passkeys)" == 1 && "$(kanna cloud --json | field identities)" == "[]" ]] || { echo "cloud_app_passkey: the account: $(kanna cloud --json)"; return 1; }
  local first; first="$(field credential <"$passkey")"

  press second
  check wait_for 20 eval '[[ "$(passkeys)" == 2 ]]' || { echo "cloud_app_passkey: Add a Passkey didn't add one: $(kanna cloud) $(tail -3 "$out/app.log")"; return 1; }
  [[ "$(field credential <"$passkey")" != "$first" ]] || { echo "cloud_app_passkey: the second passkey is the first"; return 1; }
  page Desk; page Machines
  check wait_for 15 eval '[[ "$(desk cloud.text "$d")" == "Signed in with 2 passkeys · "* ]]' || { echo "cloud_app_passkey: $(desk cloud.text "$d")"; return 1; }

  local was; was="$(kanna cloud --json | field account)"
  kanna cloud leave >/dev/null || { echo "cloud_app_passkey line $LINENO"; return 1; }
  page Desk; page Machines
  check wait_for 15 eval '[[ "$(desk cloud.second "$d")" == "Sign In with a Passkey…" ]]' || { echo "cloud_app_passkey: signed out, the page shows: $(desk cloud "$d")"; return 1; }
  press second
  check wait_for 20 eval '[[ "$(desk cloud.button "$d")" == "Sign Out…" ]]' || { echo "cloud_app_passkey: the passkey didn't sign this Mac in: $(desk cloud "$d") $(tail -3 "$out/app.log")"; return 1; }
  [[ "$(kanna cloud --json | field account)" == "$was" ]] || { echo "cloud_app_passkey: the passkey signed into another account: $(kanna cloud --json)"; return 1; }
  kanna cloud --json | python3 -c 'import json, sys
account = json.load(sys.stdin)
sys.exit(0 if next(d for d in account["devices"] if d["key"] == account["me"]).get("checked") else 1)' || { echo "cloud_app_passkey: this Mac didn't check its own passkey sign-in: $(kanna cloud --json)"; return 1; }
  sleep 0.5; snap "$d" cloud_app_passkey >/dev/null
}
