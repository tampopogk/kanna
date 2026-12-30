scenario agent_status M4
agent_status() {
  start_daemon && start_app || return 1
  kanna open --window new --name agent_statusshell >/dev/null || return 1
  kanna open --window win-1 --name agent_status --tab --cmd "$repo_root/tools/mock-agent/mock-agent" >/dev/null || return 1
  agent_status_status() { raw '{"id":1,"cmd":"debug.status"}' | field "panes.$(pane agent_status id).$1"; }
  check wait_for 5 is agent_status status idle || return 1
  check test "$(pane agent_statusshell status)" == None || return 1
  kanna focus agent_statusshell >/dev/null || return 1
  kanna send agent_status turn || return 1
  check wait_for 5 is agent_status status working || return 1
  check wait_for 10 is agent_status status needs-you || return 1
  check test "$(kanna workspace list --all --json | python3 -c 'import json, sys; print(next(p.get("status") for p in json.load(sys.stdin)["panes"] if p["name"] == "agent_status"))')" == needs-you || return 1
  kanna status explain agent_status | grep -qF 'record: state=blocked kind=permission' || { kanna status explain agent_status; return 1; }
  check wait_for 5 eval '[[ "$(agent_status_status status)" == needs-you ]]' || return 1
  kanna send agent_status 1 || return 1
  check wait_for 5 is agent_status status working || return 1
  check wait_for 10 is agent_status status idle || return 1
  check wait_for 5 eval '[[ "$(agent_status_status status)" == idle && "$(agent_status_status unread)" == True ]]' || { raw '{"id":1,"cmd":"debug.status"}'; return 1; }
  kanna focus agent_status >/dev/null || return 1
  check wait_for 5 eval '[[ "$(agent_status_status unread)" == False ]]' || return 1
  kanna send agent_status exit || return 1
  check wait_for 5 is agent_status status exited || return 1
  check wait_for 5 eval '[[ "$(agent_status_status status)" == exited ]]'
}

scenario agent_status_restart M4
agent_status_restart() {
  start_daemon || return 1
  kanna open --window new --name agent_status_restart --cmd "$repo_root/tools/mock-agent/mock-agent" >/dev/null || return 1
  check wait_for 5 is agent_status_restart status idle || return 1
  sleep 1
  stop_daemon
  start_daemon || return 1
  check wait_for 5 is agent_status_restart status idle || { kanna status explain agent_status_restart; return 1; }
  kanna status explain agent_status_restart | grep -qF 'record: state=idle' || { kanna status explain agent_status_restart; return 1; }
  kanna send agent_status_restart 'later 1.5 state=working' || return 1
  check wait_for 5 shows agent_status_restart 'later: state=working' || return 1
  stop_daemon
  sleep 2.5
  start_daemon || return 1
  check wait_for 5 is agent_status_restart status working || { kanna status explain agent_status_restart; return 1; }
  kanna send agent_status_restart 'report state=idle' || return 1
  check wait_for 5 is agent_status_restart status idle
}

scenario real_agent_messages M4
real_agent_messages() {
  local claude="${KANNA_E2E_CLAUDE:-$(command -v claude)}" codex="${KANNA_E2E_CODEX:-$(command -v codex)}"
  [[ -x "$claude" && -x "$codex" ]] || { echo "real_agent_messages: claude or codex isn't installed (or set KANNA_E2E_CLAUDE, KANNA_E2E_CODEX)"; return 1; }
  local agents="$KANNA_STATE_DIR/agents" repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/local/repo" harness="$repo_root/tools/agent-harness"
  CODEX_HOME="$agents/codex-home/.codex" start_daemon && start_app || { echo "real_agent_messages line $LINENO"; return 1; }
  mkdir -p "$agents" "$repo/.kanna" && git -C "$repo" init -q -b main && git -C "$repo" -c user.email=e@e -c user.name=e commit -q --allow-empty -m first || { echo "real_agent_messages line $LINENO"; return 1; }
  repo="$(cd "$repo" && pwd -P)"
  machine_runners 1
  python3 -I "$harness/mock_server.py" --log "$agents/mock.jsonl" >"$agents/port" 2>"$agents/mock.log" &
  check wait_for 10 eval '[[ -s "$agents/port" ]]' || { echo "real_agent_messages: the mock model didn't start"; return 1; }
  local port agent real; port="$(cat "$agents/port")"
  for agent in claude codex; do
    [[ $agent == claude ]] && real="$claude" || real="$codex"
    python3 -I "$harness/isolate.py" --agent $agent --real "$real" --home "$agents/$agent-home" --port "$port" --trust "$repo" --out "$agents/bin/$agent" || { echo "real_agent_messages line $LINENO"; return 1; }
  done
  in_repo() { (cd "$repo" && kanna "$@"); }
  heard() { python3 -c 'import json, sys
print(sum(1 for l in map(json.loads, open(sys.argv[1])) if sys.argv[2] in l.get("last", "") + l.get("prompt", "")))' "$agents/mock.jsonl" "$1"; }
  state_of() { raw '{"id":1,"cmd":"tasks","args":{"action":"list"}}' | python3 -c 'import json, sys
t = [t for t in json.load(sys.stdin)["shelf"] if t["id"] == sys.argv[1]][0]
print("running" if t.get("running") else "stopped" if t.get("folder") else "waiting", t.get("held") or "-")' "$1"; }
  local id said term list
  in_repo task new "claude busy" "LONG_SLEEP one" --agent "$agents/bin/claude" >/dev/null || { echo "real_agent_messages line $LINENO"; return 1; }
  id="$(tid 1)"
  check wait_for 60 eval '[[ "$(heard "LONG_SLEEP one")" -ge 1 ]]' || { echo "real_agent_messages: claude's first message didn't reach the mock model"; return 1; }
  term="$(state_of "$id" | cut -d' ' -f2)"
  check wait_for 10 is "$term" status working || { echo "real_agent_messages: claude never showed as working"; kanna read "$term"; return 1; }
  said="$(in_repo task send "$id" "PEER_NOTE_ONE")"
  [[ "$said" == "delivered, not read yet: "*" is mid-turn and reads it at its next step" ]] || { echo "real_agent_messages: send said: $said"; return 1; }
  check wait_for 5 shows "$term" "Message from @peer" || { echo "real_agent_messages: claude didn't show the message mid-turn"; kanna read "$term"; tail -5 "$out/daemon.log"; return 1; }
  list="$(in_repo task messages "$id")"
  [[ "$list" == *"waiting  PEER_NOTE_ONE"* ]] || { echo "real_agent_messages: mid-turn, task messages shows: $list"; return 1; }
  check wait_for 40 eval '[[ "$(state_of "$id")" == stopped* ]]' || { echo "real_agent_messages: the runner didn't stop claude after its turn: $(state_of "$id")"; kanna read "$term"; return 1; }
  [[ "$(heard PEER_NOTE_ONE)" == 1 ]] || { echo "real_agent_messages: the model heard the message $(heard PEER_NOTE_ONE) times"; return 1; }
  [[ "$(in_repo task messages "$id")" == *delivered* ]] || { echo "real_agent_messages: not delivered: $(in_repo task messages "$id")"; return 1; }
  in_repo task new "claude stopped" "LONG_SLEEP two" --agent "$agents/bin/claude" >/dev/null || { echo "real_agent_messages line $LINENO"; return 1; }
  id="$(tid 2)"
  check wait_for 60 eval '[[ "$(heard "LONG_SLEEP two")" -ge 1 ]]' || { echo "real_agent_messages: the second task didn't start"; return 1; }
  term="$(state_of "$id" | cut -d' ' -f2)"
  check wait_for 10 is "$term" status working || { echo "real_agent_messages: the second task never showed as working"; return 1; }
  in_repo task send "$id" "PEER_NOTE_TWO" >/dev/null || { echo "real_agent_messages line $LINENO"; return 1; }
  check wait_for 5 shows "$term" "Message from @peer" || { echo "real_agent_messages: the second message didn't show"; kanna read "$term"; return 1; }
  in_repo task stop "$id" >/dev/null || { echo "real_agent_messages line $LINENO"; return 1; }
  check wait_for 60 eval '[[ "$(heard PEER_NOTE_TWO)" -ge 1 && "$(in_repo task messages "$id")" == *delivered* ]]' || { echo "real_agent_messages: a message Claude held when it was stopped was lost: $(state_of "$id"), $(in_repo task messages "$id")"; tail -8 "$out/daemon.log"; return 1; }
  check wait_for 40 eval '[[ "$(state_of "$id")" == stopped* ]]' || { echo "real_agent_messages: the woken task wasn't stopped: $(state_of "$id")"; return 1; }
  in_repo task new "claude killed" "LONG_SLEEP three" --agent "$agents/bin/claude" >/dev/null || { echo "real_agent_messages line $LINENO"; return 1; }
  id="$(tid 3)"
  check wait_for 60 eval '[[ "$(heard "LONG_SLEEP three")" -ge 1 ]]' || { echo "real_agent_messages: the third task didn't start"; return 1; }
  term="$(state_of "$id" | cut -d' ' -f2)"
  check wait_for 10 is "$term" status working || { echo "real_agent_messages: the third task never showed as working"; return 1; }
  in_repo task send "$id" "PEER_NOTE_THREE" >/dev/null || { echo "real_agent_messages line $LINENO"; return 1; }
  check wait_for 5 shows "$term" "Message from @peer" || { echo "real_agent_messages: the third message didn't show"; kanna read "$term"; return 1; }
  [[ "$(heard PEER_NOTE_THREE)" == 0 ]] || { echo "real_agent_messages: the model already had the third message"; return 1; }
  local victim; victim="$(cd "$agents/claude-home/.claude/sessions" && ls -t | head -1)"; victim="${victim%.json}"
  [[ "$victim" =~ ^[0-9]+$ ]] || { echo "real_agent_messages: no claude to kill: $victim"; return 1; }
  kill -9 "$victim" || { echo "real_agent_messages line $LINENO"; return 1; }
  check wait_for 60 eval '[[ "$(heard PEER_NOTE_THREE)" -ge 1 && "$(in_repo task messages "$id")" == *delivered* ]]' || { echo "real_agent_messages: a message Claude held when it was killed was lost: $(state_of "$id"), $(in_repo task messages "$id")"; tail -8 "$out/daemon.log"; return 1; }
  check wait_for 40 eval '[[ "$(state_of "$id")" == stopped* ]]' || { echo "real_agent_messages: the woken task wasn't stopped: $(state_of "$id")"; return 1; }
  in_repo task new "codex busy" "PLAIN_TURN codex" --agent "$agents/bin/codex" >/dev/null || { echo "real_agent_messages line $LINENO"; return 1; }
  id="$(tid 4)"
  check wait_for 60 eval '[[ "$(heard "PLAIN_TURN codex")" -ge 1 ]]' || { echo "real_agent_messages: codex's first message didn't reach the mock model"; return 1; }
  term="$(state_of "$id" | cut -d' ' -f2)"
  in_repo task send "$id" "PEER_NOTE_CODEX" | grep -q "^queued: .* has it in Codex's queue and reads it once its turn is over" || { echo "real_agent_messages: send to a busy codex didn't say it waits"; return 1; }
  check wait_for 40 shows "$term" "PEER_NOTE_CODEX" || { echo "real_agent_messages: codex didn't get its message"; kanna read "$term"; return 1; }
  check shows "$term" "Line 12 of a slow streamed answer" || { echo "real_agent_messages: the message cut codex's answer short"; kanna read "$term"; return 1; }
  check wait_for 15 eval '[[ "$(in_repo task messages "$id")" == *delivered* ]]' || { echo "real_agent_messages: codex's message left the queue but isn't delivered: $(in_repo task messages "$id")"; return 1; }
  check wait_for 40 eval '[[ "$(state_of "$id")" == stopped* ]]' || { echo "real_agent_messages: the runner didn't stop codex: $(state_of "$id")"; return 1; }
  in_repo task new "codex esc" "PLAIN_TURN esc" --agent "$agents/bin/codex" >/dev/null || { echo "real_agent_messages line $LINENO"; return 1; }
  id="$(tid 5)"
  check wait_for 60 eval '[[ "$(heard "PLAIN_TURN esc")" -ge 1 ]]' || { echo "real_agent_messages: the esc task didn't start"; return 1; }
  term="$(state_of "$id" | cut -d' ' -f2)"
  in_repo task send "$id" "PEER_NOTE_ESC" >/dev/null || { echo "real_agent_messages line $LINENO"; return 1; }
  sleep 1
  kanna send-key "$term" escape >/dev/null || { echo "real_agent_messages line $LINENO"; return 1; }
  check wait_for 20 shows "$term" "PEER_NOTE_ESC" || { echo "real_agent_messages: a message left queued by Esc never ran"; kanna read "$term"; return 1; }
  check wait_for 15 eval '[[ "$(in_repo task messages "$id")" == *delivered* ]]' || { echo "real_agent_messages: the esc message isn't delivered: $(in_repo task messages "$id")"; return 1; }
}

scenario real_agent_last_words M4
real_agent_last_words() {
  local claude="${KANNA_E2E_CLAUDE:-$(command -v claude)}" codex="${KANNA_E2E_CODEX:-$(command -v codex)}"
  [[ -x "$claude" && -x "$codex" ]] || { echo "real_agent_last_words: claude and codex must be installed (or set KANNA_E2E_CLAUDE, KANNA_E2E_CODEX)"; return 1; }
  local agents="$KANNA_STATE_DIR/agents" repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/local/repo" harness="$repo_root/tools/agent-harness"
  CODEX_HOME="$agents/codex-home/.codex" CLAUDE_CONFIG_DIR="$agents/claude-home/.claude" start_daemon || { echo "real_agent_last_words line $LINENO"; return 1; }
  mkdir -p "$agents" "$repo" && git -C "$repo" init -q -b main && git -C "$repo" -c user.email=e@e -c user.name=e commit -q --allow-empty -m first || { echo "real_agent_last_words line $LINENO"; return 1; }
  repo="$(cd "$repo" && pwd -P)"
  python3 -I "$harness/mock_server.py" --log "$agents/mock.jsonl" >"$agents/port" 2>"$agents/mock.log" &
  check wait_for 10 eval '[[ -s "$agents/port" ]]' || { echo "real_agent_last_words: the mock model didn't start"; return 1; }
  local port agent real id words; port="$(cat "$agents/port")"
  for agent in claude codex; do
    [[ $agent == claude ]] && real="$claude" || real="$codex"
    python3 -I "$harness/isolate.py" --agent $agent --real "$real" --home "$agents/$agent-home" --port "$port" --trust "$repo" --out "$agents/bin/$agent" || { echo "real_agent_last_words line $LINENO"; return 1; }
    id="$(cd "$repo" && kanna task new "$agent words" "LAST_WORDS $agent" --agent "$agents/bin/$agent" | sed -n 's/^added \(task-[0-9a-f]*\).*/\1/p')"
    kanna task start "$id" >/dev/null || { echo "real_agent_last_words: $agent's task didn't start"; return 1; }
    check wait_for 60 shows "$agent words" "Agent status probe" || { echo "real_agent_last_words: $agent didn't show the mock's answer"; kanna read "$agent words"; return 1; }
    check wait_for 20 eval 'words="$(raw "{\"id\":1,\"cmd\":\"phone\",\"args\":{\"request\":\"here.read\",\"task\":\"$id\"}}" | field said.0.text)"; [[ "$words" == *"Agent status probe"* ]]' || { echo "real_agent_last_words: $agent's last words were [$words]"; find "$agents/$agent-home" -name '*.jsonl' | tail -3; find "$agents/$agent-home" -name '*.jsonl' | tail -1 | xargs tail -2 | cut -c1-400; grep "last words" "$out/daemon.log" | tail -3; return 1; }
  done
}

scenario real_agent_tasks M4
real_agent_tasks() {
  local logged; logged="$(cat "$out/daemon.log" 2>/dev/null | wc -l)"
  local claude="${KANNA_E2E_CLAUDE:-$(command -v claude)}" codex="${KANNA_E2E_CODEX:-$(command -v codex)}"
  [[ -x "$claude" ]] || { echo "real_agent_tasks: claude isn't installed (or set KANNA_E2E_CLAUDE)"; return 1; }
  [[ -x "$codex" ]] || { echo "real_agent_tasks: codex isn't installed (or set KANNA_E2E_CODEX)"; return 1; }
  local agents="$KANNA_STATE_DIR/agents" repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/local/repo" harness="$repo_root/tools/agent-harness"
  CODEX_HOME="$agents/codex-home/.codex" start_daemon && start_app || { echo "real_agent_tasks line $LINENO"; return 1; }
  mkdir -p "$agents" "$repo" && git -C "$repo" init -q -b main && git -C "$repo" -c user.email=e@e -c user.name=e commit -q --allow-empty -m first || { echo "real_agent_tasks line $LINENO"; return 1; }
  repo="$(cd "$repo" && pwd -P)"
  python3 -I "$harness/mock_server.py" --log "$agents/mock.jsonl" >"$agents/port" 2>"$agents/mock.log" &
  check wait_for 10 eval '[[ -s "$agents/port" ]]' || { echo "real_agent_tasks: the mock model didn't start"; return 1; }
  local port; port="$(cat "$agents/port")"
  local agent real
  for agent in claude codex; do
    [[ $agent == claude ]] && real="$claude" || real="$codex"
    python3 -I "$harness/isolate.py" --agent $agent --real "$real" --home "$agents/$agent-home" --port "$port" --trust "$repo" --out "$agents/bin/$agent" --cli "$bin/kanna" || { echo "real_agent_tasks line $LINENO"; return 1; }
  done
  asked() { python3 -c 'import json, sys
lines = [json.loads(l) for l in open(sys.argv[1])]
print(sum(1 for l in lines if l.get("turn") and sys.argv[2] in l["prompt"] and (len(sys.argv) < 4 or any(sys.argv[3] in h for h in l["history"]))))' "$agents/mock.jsonl" "$@"; }
  local id task first second said
  for agent in claude codex; do
    first="RESUME_FIRST $agent" second="RESUME_SECOND $agent"
    id="$(cd "$repo" && kanna task new "$agent task" "$first" --agent "$agents/bin/$agent" | sed -n 's/^added \(task-[0-9a-f]*\).*/\1/p')"
    [[ "$id" =~ ^task-[0-9a-f]{4,8}$ ]] || { echo "real_agent_tasks: $agent's task wasn't added"; return 1; }
    kanna task start "$id" >/dev/null || { echo "real_agent_tasks: $agent's task didn't start"; return 1; }
    check wait_for 60 eval '[[ "$(asked "$first")" == 1 ]]' || { echo "real_agent_tasks: $agent's first message didn't reach the mock model"; kanna read "$agent task"; return 1; }
    [[ "$(asked "You're a task's agent in Kanna (terminal $(pane "$agent task" id)), in your task's worktree. Your task: $first")" == 1 ]] || { echo "real_agent_tasks: $agent wasn't told it's a task's agent"; tail -1 "$agents/mock.jsonl" | cut -c1-300; return 1; }
    check wait_for 30 shows "$agent task" "Agent status probe" || { echo "real_agent_tasks: $agent didn't show the mock's answer"; kanna read "$agent task"; return 1; }
    check wait_for 10 grep -rqs "Agent status probe" "$agents/$agent-home" || { echo "real_agent_tasks: $agent didn't save its answer"; return 1; }
    if [[ $agent == codex ]]; then
      local session; session="$(grep -rhos '"session_meta","payload":{[^}]*' "$agents/codex-home/.codex/sessions" | sed -n 's/.*"id":"\([0-9a-f-]*\)".*/\1/p' | head -1)"
      [[ -n "$session" ]] || { echo "real_agent_tasks: codex wrote no session"; return 1; }
      check wait_for 10 eval '[[ "$(pane "$agent task" cmd)" == *" resume '"'"'$session'"'"'" ]]' || { echo "real_agent_tasks: codex's pane doesn't resume its session $session: $(pane "$agent task" cmd)"; return 1; }
    fi
    kanna restart "$agent task" >/dev/null || { echo "real_agent_tasks: $agent's pane didn't restart"; return 1; }
    check wait_for 60 eval 'shows "$agent task" "$first" && shows "$agent task" "Agent status probe"' || { echo "real_agent_tasks: $agent didn't restart into its conversation"; kanna read "$agent task"; return 1; }
    sleep 3
    [[ "$(asked "$first")" == 1 ]] || { echo "real_agent_tasks: $agent restarted with its first message instead of resuming"; return 1; }
    ! shows "$agent task" "read-only" || { echo "real_agent_tasks: $agent came back read-only after its restart"; kanna read "$agent task"; return 1; }
    kanna send "$agent task" "RESTART_PROBE $agent" || { echo "real_agent_tasks line $LINENO"; return 1; }
    check wait_for 60 eval '[[ "$(asked "RESTART_PROBE $agent" "$first")" -ge 1 ]]' || { echo "real_agent_tasks: $agent didn't take a prompt after its restart"; kanna read "$agent task"; return 1; }
    sleep 3
    check wait_for 30 eval '[[ "$(raw "{\"id\":1,\"cmd\":\"status\",\"args\":{\"action\":\"explain\",\"pane\":\"$agent task\"}}" | field status)" == idle ]]' || { echo "real_agent_tasks: $agent didn't go idle after the prompt"; kanna read "$agent task"; return 1; }
    kanna task pick "$id" >/dev/null || { echo "real_agent_tasks: $agent's task didn't move to the Shelf"; return 1; }
    task="$(pane "$agent task" id)"
    [[ "$(kanna task shelve "$task")" == "moved $id to the Shelf"* ]] || { echo "real_agent_tasks: $agent's task didn't move back to the Shelf as $id"; return 1; }
    [[ "$(kanna task stop "$id")" == "stopped $id on the Shelf; "* ]] || { echo "real_agent_tasks: $agent's task didn't stop"; return 1; }
    check is "$agent task" state exited || { echo "real_agent_tasks: $agent is still running"; return 1; }
    said="$(kanna read "$agent task" | tr -d '\r\n' | grep -oE "$agent( --?[^ ]+( [^- ][^ ]*)?)* (--)?resume [0-9a-f-]{36}" | tail -1 | grep -oE '[0-9a-f-]{36}$')"
    [[ -n "$said" ]] || { echo "real_agent_tasks: $agent didn't say its session as it quit"; kanna read "$agent task" --lines 60; return 1; }
    ! tail -n +"$((logged + 1))" "$out/daemon.log" | grep -E "in $task (has no quit keys|didn't quit)|quit keys in $task " || { echo "real_agent_tasks: $agent was hung up"; return 1; }
    [[ "$(raw '{"id":1,"cmd":"tasks","args":{"action":"list"}}' | python3 -c 'import json, sys; print(next(t for t in json.load(sys.stdin)["shelf"] if t["id"].startswith(sys.argv[1])).get("session"))' "$id")" == "$said" ]] || { echo "real_agent_tasks: the session $agent said ($said) wasn't kept"; return 1; }
    [[ "$(kanna task start "$id")" == "started $id again on the Shelf: "* ]] || { echo "real_agent_tasks: $agent's task didn't start again"; return 1; }
    [[ "$(raw '{"id":1,"cmd":"list"}' | python3 -c 'import json, sys; print(next(p.get("cmd") for p in json.load(sys.stdin)["panes"] if p.get("name") == sys.argv[1]))' "$agent task")" == *"resume '$said'"* ]] || { echo "real_agent_tasks: $agent didn't start again with the session it said"; raw '{"id":1,"cmd":"list"}'; return 1; }
    check wait_for 60 eval 'shows "$agent task" "$first" && shows "$agent task" "Agent status probe"' || { echo "real_agent_tasks: $agent didn't come back to its conversation"; kanna read "$agent task"; return 1; }
    sleep 3
    [[ "$(asked "$first")" == 1 ]] || { echo "real_agent_tasks: $agent started again with its first message instead of resuming"; return 1; }
    kanna send "$agent task" "$second" || { echo "real_agent_tasks line $LINENO"; return 1; }
    check wait_for 60 eval '[[ "$(asked "$second" "$first")" -ge 1 ]]' || { echo "real_agent_tasks: $agent's next message didn't carry its conversation"; kanna read "$agent task"; tail -3 "$agents/mock.jsonl" | cut -c1-300; return 1; }
    said="$(cd "$repo" && kanna task send "$id" "MESSAGE_PROBE $agent")" || { echo "real_agent_tasks line $LINENO"; return 1; }
    [[ "$said" != *warning* ]] || { echo "real_agent_tasks: $agent can't take a message: $said"; return 1; }
    check wait_for 60 eval '[[ "$(asked "] MESSAGE_PROBE $agent" "$first")" -ge 1 ]]' || { echo "real_agent_tasks: the message to $agent didn't reach it"; kanna read "$agent task"; grep -o 'MESSAGE_PROBE.\{0,200\}' "$agents/mock.jsonl" | tail -3; tail -2 "$agents/mock.jsonl" | cut -c1-600; kanna task messages "$id"; tail -n +"$((logged + 1))" "$out/daemon.log" | grep -i message | tail -5; return 1; }
    sleep 3
    check wait_for 30 eval '[[ "$(raw "{\"id\":1,\"cmd\":\"status\",\"args\":{\"action\":\"explain\",\"pane\":\"$agent task\"}}" | field status)" == idle ]]' || { echo "real_agent_tasks: $agent didn't go idle after the message"; return 1; }
    local before; before="$(wc -l <"$out/daemon.log")"
    [[ "$(kanna task stop "$id")" == "stopped $id on the Shelf; "* ]] || { echo "real_agent_tasks: $agent's task didn't stop at its prompt"; return 1; }
    check is "$agent task" state exited || { echo "real_agent_tasks: $agent at its prompt is still running"; return 1; }
    ! tail -n +"$((before + 1))" "$out/daemon.log" | grep -E "$agent's box in |$agent in [^ ]+ didn't (exit|quit)" || { echo "real_agent_tasks: $agent wasn't quit by /exit"; return 1; }
    ! grep -rqsE --include='*.jsonl' 'Request interrupted|turn_aborted' "$agents/$agent-home" || { echo "real_agent_tasks: $agent's transcript has an interruption"; return 1; }
    local own own_pane
    own="$(cd "$repo" && kanna task new "$agent own" "OWN_STOP $agent" --agent "$agents/bin/$agent" | sed -n 's/^added \(task-[0-9a-f]*\).*/\1/p')"
    kanna task start "$own" >/dev/null || { echo "real_agent_tasks: $agent's own task didn't start"; return 1; }
    check wait_for 60 eval '[[ "$(raw "{\"id\":1,\"cmd\":\"tasks\",\"args\":{\"action\":\"list\"}}" | python3 -c "import json, sys; print(next((t.get(\"stopped\") or \"-\") if not t.get(\"running\") else \"running\" for t in json.load(sys.stdin)[\"shelf\"] if t[\"id\"] == sys.argv[1]))" "$own")" != running ]] && is "$agent own" state exited' || { echo "real_agent_tasks: $agent's own kanna task stop didn't stop it"; grep "OWN_STOP" "$agents/mock.jsonl" | python3 -c 'import json, sys
for l in sys.stdin: e = json.loads(l); print(json.dumps(e["turn"])[:300], e["last"][:600])'; return 1; }
    own_pane="$(pane "$agent own" id)"
    [[ "$(asked "OWN_STOP $agent")" -ge 2 ]] || { echo "real_agent_tasks: $agent didn't finish its turn before it quit"; kanna read "$agent own"; return 1; }
    ! tail -n +"$((before + 1))" "$out/daemon.log" | grep -E "$own_pane isn't at rest|$agent's box in $own_pane|$agent in $own_pane didn't" || { echo "real_agent_tasks: $agent's own stop didn't wait for its turn and quit it by /exit"; return 1; }
    ! grep -rqsE --include='*.jsonl' 'Request interrupted|turn_aborted' "$agents/$agent-home" || { echo "real_agent_tasks: $agent's own stop left an interruption in its transcript"; return 1; }
    [[ "$(kanna task start "$own")" == "started $own again on the Shelf: "* ]] || { echo "real_agent_tasks: $agent's own task didn't start again"; return 1; }
    check wait_for 60 eval '[[ "$(raw "{\"id\":1,\"cmd\":\"list\"}" | python3 -c "import json, sys; print(next(p.get(\"cmd\") for p in json.load(sys.stdin)[\"panes\"] if p.get(\"name\") == sys.argv[1]))" "$agent own")" == *resume* ]] && shows "$agent own" "OWN_STOP $agent"' || { echo "real_agent_tasks: $agent didn't resume after its own stop"; kanna read "$agent own"; return 1; }
    sleep 3
    check wait_for 30 eval '[[ "$(raw "{\"id\":1,\"cmd\":\"status\",\"args\":{\"action\":\"explain\",\"pane\":\"$agent own\"}}" | field status)" == idle ]]' || { echo "real_agent_tasks: $agent didn't go idle after its own stop"; return 1; }
    kanna send "$agent own" "OWN_DONE $agent" || { echo "real_agent_tasks line $LINENO"; return 1; }
    check wait_for 60 eval '[[ "$(cd "$repo" && kanna task list "$own")" == *"is done"* ]]' || { echo "real_agent_tasks: $agent's own kanna task done didn't end it"; (cd "$repo" && kanna task list "$own"); return 1; }
    [[ "$(asked "OWN_DONE $agent" "OWN_STOP $agent")" -ge 2 ]] || { echo "real_agent_tasks: $agent's own Done didn't carry its conversation, or its turn didn't finish"; return 1; }
    ! tail -n +"$((before + 1))" "$out/daemon.log" | grep -E "$own_pane isn't at rest|$agent's box in $own_pane|$agent in $own_pane didn't" || { echo "real_agent_tasks: $agent's own Done didn't wait for its turn and quit it by /exit"; return 1; }
    ! grep -rqsE --include='*.jsonl' 'Request interrupted|turn_aborted' "$agents/$agent-home" || { echo "real_agent_tasks: $agent's own Done left an interruption in its transcript"; return 1; }
    [[ "$(kanna task start "$id")" == "started $id again on the Shelf: "* ]] || { echo "real_agent_tasks: $agent's task didn't start after /exit"; return 1; }
    check wait_for 60 eval 'shows "$agent task" "Agent status probe"' || { echo "real_agent_tasks: $agent didn't come back after /exit"; kanna read "$agent task"; return 1; }
    sleep 3
    check wait_for 30 eval '[[ "$(raw "{\"id\":1,\"cmd\":\"status\",\"args\":{\"action\":\"explain\",\"pane\":\"$agent task\"}}" | field status)" == idle ]]' || { echo "real_agent_tasks: $agent didn't go idle after it came back"; return 1; }
    raw "{\"id\":1,\"cmd\":\"send\",\"args\":{\"pane\":\"$agent task\",\"text\":\"DRAFT_PROBE $agent\",\"enter\":false}}" >/dev/null || { echo "real_agent_tasks line $LINENO"; return 1; }
    check wait_for 10 shows "$agent task" "DRAFT_PROBE" || { echo "real_agent_tasks: $agent's draft didn't show"; kanna read "$agent task"; return 1; }
    [[ "$(kanna task stop "$id")" == "stopped $id on the Shelf; "* ]] || { echo "real_agent_tasks: $agent's task with a draft didn't stop"; return 1; }
    check is "$agent task" state exited || { echo "real_agent_tasks: $agent with a draft is still running"; return 1; }
    tail -n +"$((before + 1))" "$out/daemon.log" | grep -q "$agent's box in " || { echo "real_agent_tasks: $agent's draft wasn't seen"; tail -20 "$out/daemon.log"; return 1; }
    [[ "$(asked "DRAFT_PROBE")" == 0 ]] || { echo "real_agent_tasks: $agent's draft was sent"; return 1; }
    ! tail -n +"$((before + 1))" "$out/daemon.log" | grep -E "$agent in [^ ]+ didn't quit" || { echo "real_agent_tasks: $agent with a draft was hung up"; return 1; }
  done
  stop_agents
}

scenario real_agent_program_status M4
real_agent_program_status() {
  local claude="${KANNA_E2E_CLAUDE:-$(command -v claude)}" codex="${KANNA_E2E_CODEX:-$(command -v codex)}"
  [[ -x "$claude" ]] || { echo "real_agent_program_status: claude isn't installed (or set KANNA_E2E_CLAUDE)"; return 1; }
  [[ -x "$codex" ]] || { echo "real_agent_program_status: codex isn't installed (or set KANNA_E2E_CODEX)"; return 1; }
  start_daemon && start_app || { echo "real_agent_program_status line $LINENO"; return 1; }
  local agents="$KANNA_STATE_DIR/agents" repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/local/repo" harness="$repo_root/tools/agent-harness"
  mkdir -p "$agents" "$repo" && git -C "$repo" init -q -b main && git -C "$repo" -c user.email=e@e -c user.name=e commit -q --allow-empty -m first || { echo "real_agent_program_status line $LINENO"; return 1; }
  repo="$(cd "$repo" && pwd -P)"
  python3 -I "$harness/mock_server.py" --log "$agents/mock.jsonl" >"$agents/port" 2>"$agents/mock.log" &
  check wait_for 10 eval '[[ -s "$agents/port" ]]' || { echo "real_agent_program_status: the mock model didn't start"; return 1; }
  reported() { raw "{\"id\":1,\"cmd\":\"status\",\"args\":{\"action\":\"explain\",\"pane\":\"$1\"}}" | python3 -c 'import json, sys; r = json.load(sys.stdin); print((r.get("reported") or {}).get("state"), r.get("status"))'; }
  message() { raw "{\"id\":1,\"cmd\":\"status\",\"args\":{\"action\":\"explain\",\"pane\":\"$1\"}}" | field reported.message; }
  local agent real pane into=new
  for agent in claude codex; do
    [[ $agent == claude ]] && real="$claude" || real="$codex"
    pane="$agent reporting"
    python3 -I "$harness/isolate.py" --agent $agent --real "$real" --home "$agents/$agent-home" --port "$(cat "$agents/port")" --trust "$repo" --out "$agents/bin/$agent" || { echo "real_agent_program_status line $LINENO"; return 1; }
    kanna open --window "$into" --name "$pane" --cwd "$repo" --cmd "$agents/bin/$agent" >/dev/null || { echo "real_agent_program_status line $LINENO"; return 1; }
    into=win-1
    check wait_for 60 shows "$pane" "for shortcuts\\|shift+tab" || { echo "real_agent_program_status: $agent didn't start"; kanna read "$pane"; return 1; }
    kanna send "$pane" "PLAIN_TURN" || { echo "real_agent_program_status line $LINENO"; return 1; }
    check wait_for 30 eval '[[ "$(reported "$pane")" == "working working" ]]' || { echo "real_agent_program_status: $agent's turn wasn't working from OSC 7501 but $(reported "$pane")"; kanna status explain "$pane"; kanna read "$pane"; tail -2 "$agents/mock.jsonl" | cut -c1-300; return 1; }
    check wait_for 60 eval '[[ "$(reported "$pane")" =~ ^(idle|done)" idle"$ ]]' || { echo "real_agent_program_status: $agent's turn didn't end idle from OSC 7501 but $(reported "$pane")"; kanna status explain "$pane"; kanna read "$pane"; return 1; }
    shows "$pane" "slow streamed answer" || { echo "real_agent_program_status: $agent didn't show the mock's answer"; kanna read "$pane"; return 1; }
    if [[ $agent == claude ]]; then
      rm -f "$repo/background-done.txt"
      kanna send "$pane" "SHELL_IN_BACKGROUND" || { echo "real_agent_program_status line $LINENO"; return 1; }
      check wait_for 60 eval 'shows "$pane" "SHELL_IN_BACKGROUND_DONE" && [[ "$(message "$pane") $(reported "$pane")" == "1 shell still running working working" ]]' || { echo "real_agent_program_status: claude's turn didn't end working with its background shell running but \"$(message "$pane")\" $(reported "$pane")"; kanna read "$pane"; return 1; }
      [[ ! -e "$repo/background-done.txt" ]] || { echo "real_agent_program_status: claude's background shell ended before its turn did"; return 1; }
      check wait_for 30 eval '[[ -e "$repo/background-done.txt" ]]' || { echo "real_agent_program_status: claude's background shell didn't finish"; return 1; }
      check wait_for 60 eval '[[ "$(reported "$pane")" =~ ^(idle|done)" idle"$ ]]' || { echo "real_agent_program_status: claude wasn't idle once its background shell ended but $(reported "$pane")"; kanna read "$pane"; return 1; }
    fi
    [[ $agent == codex ]] || continue
    kanna send "$pane" "BACKGROUND_TURN" || { echo "real_agent_program_status line $LINENO"; return 1; }
    check wait_for 60 eval 'shows "$pane" "BACKGROUND_DONE" && shows "$pane" "Worked for" && shows "$pane" "background terminal running"' || { echo "real_agent_program_status: codex's turn didn't end with a background terminal running"; kanna read "$pane"; return 1; }
    sleep 3
    [[ "$(reported "$pane")" == "working working" ]] || { echo "real_agent_program_status: codex with a background terminal running wasn't working but $(reported "$pane")"; kanna status explain "$pane"; kanna read "$pane"; return 1; }
    kanna send "$pane" "/stop" || { echo "real_agent_program_status line $LINENO"; return 1; }
    check wait_for 30 eval '[[ "$(reported "$pane")" =~ ^(idle|done)" idle"$ ]]' || { echo "real_agent_program_status: codex wasn't idle once /stop closed its background terminal but $(reported "$pane")"; kanna status explain "$pane"; kanna read "$pane"; return 1; }
  done
  stop_agents
}

scenario send_submits M4
send_submits() {
  local claude="${KANNA_E2E_CLAUDE:-$(command -v claude)}" codex="${KANNA_E2E_CODEX:-$(command -v codex)}"
  [[ -x "$claude" ]] || { echo "send_submits: claude isn't installed (or set KANNA_E2E_CLAUDE)"; return 1; }
  start_daemon || return 1
  local shell name into=new
  for shell in "zsh -f" "bash --norc --noprofile"; do
    name="send_${shell%% *}"
    kanna open --window "$into" --name "$name" --cmd "exec $shell" >/dev/null || return 1
    into=win-1
    kanna send "$name" "echo $name-\$((40+2))" || return 1
    check wait_for 5 shows "$name" "^$name-42" || { kanna read "$name"; return 1; }
  done
  kanna open --window win-1 --name send_cat --cmd "exec cat" >/dev/null || return 1
  kanna send send_cat send_cat-LINE || return 1
  check wait_for 5 eval '[[ "$(kanna read send_cat | grep -c send_cat-LINE)" == 2 ]]' || { kanna read send_cat; return 1; }
  local agents="$KANNA_STATE_DIR/agents" repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/local/repo" harness="$repo_root/tools/agent-harness"
  mkdir -p "$agents" "$repo" && git -C "$repo" init -q -b main || return 1
  repo="$(cd "$repo" && pwd -P)"
  python3 -I "$harness/mock_server.py" --log "$agents/mock.jsonl" >"$agents/port" 2>"$agents/mock.log" &
  check wait_for 10 eval '[[ -s "$agents/port" ]]' || { echo "send_submits: the mock model didn't start"; return 1; }
  sent() { python3 -c 'import json, sys
print(sum(1 for l in map(json.loads, open(sys.argv[1])) if l.get("turn") and any(sys.argv[2] in h for h in l["history"])))' "$agents/mock.jsonl" "$1"; }
  local agent real i rounds="${KANNA_E2E_SEND_ROUNDS:-10}" long
  long="$(printf 'a long message, as a planner writes one, %.0s' $(seq 12))"
  for agent in claude codex; do
    [[ $agent == claude ]] && real="$claude" || real="$codex"
    [[ -x "$real" ]] || { echo "send_submits: $agent isn't installed, so only the others were checked"; continue; }
    python3 -I "$harness/isolate.py" --agent $agent --real "$real" --home "$agents/$agent-home" --port "$(cat "$agents/port")" --trust "$repo" --out "$agents/bin/$agent" || return 1
    kanna open --window win-1 --name "send_$agent" --cwd "$repo" --cmd "$agents/bin/$agent" >/dev/null || return 1
    check wait_for 60 is "send_$agent" status idle || { kanna read "send_$agent"; return 1; }
    sleep 2
    for i in $(seq "$rounds"); do
      kanna send "send_$agent" "SEND_IDLE $agent $i: $long" || return 1
      kanna send "send_$agent" "SEND_BUSY $agent $i: $long" || return 1
      check wait_for 30 eval '[[ "$(sent "SEND_IDLE $agent $i:")" -ge 1 ]]' || { echo "send_submits: a message sent to idle $agent wasn't submitted"; kanna read "send_$agent"; return 1; }
      check wait_for 30 eval '[[ "$(sent "SEND_BUSY $agent $i:")" -ge 1 ]]' || { echo "send_submits: a message sent to busy $agent wasn't submitted"; kanna read "send_$agent"; return 1; }
      check wait_for 30 is "send_$agent" status idle || { kanna read "send_$agent"; return 1; }
    done
  done
  stop_agents
}

scenario codex_task M4
codex_task() {
  start_daemon && start_app || { echo "codex_task line $LINENO"; return 1; }
  local repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/local/repo" fake="$KANNA_STATE_DIR/agents" w folder
  mkdir -p "$repo/.kanna" "$fake" && git -C "$repo" init -q -b main && git -C "$repo" -c user.email=e@e -c user.name=e commit -q --allow-empty -m first || { echo "codex_task line $LINENO"; return 1; }
  ln -s "$mock_agent" "$fake/codex"
  repo="$(cd "$repo" && pwd -P)"
  in_repo() { (cd "$repo" && kanna "$@"); }
  printf '{"version": 1, "shelf": {"runners": 0}, "tasks": {"agent": "%s"}, "agents": {"prompts": "skip"}}\n' "$fake/codex" >"$KANNA_AGENTS_HOME/.kanna-v4/config.json"
  printf '{"tasks": {"agent": "touch %s/owned; claude"}}\n' "$KANNA_STATE_DIR" >"$repo/.kanna/config.json"
  in_repo task new "Codex task" "run git branch -m codex-mock-work" >/dev/null || { echo "codex_task line $LINENO"; return 1; }
  check test "$(in_repo --json task list | field shelf.0.agent)" == "$fake/codex" || { echo "codex_task: tasks.agent in your config wasn't the task's agent, or the repo's command was taken"; in_repo --json task list; return 1; }
  in_repo task list | placed | grep -qE '^'"$(sid 1)"' +Codex task +Shelf +stopped$' || { echo "codex_task: task list names the default agent"; in_repo task list; return 1; }
  w="$(cd / && kanna "$repo")" && [[ "$w" =~ ^opened\ (d[0-9]+) ]] && w="${BASH_REMATCH[1]}" || { echo "codex_task line $LINENO: $w"; return 1; }
  desk() { raw "{\"id\":1,\"cmd\":\"debug.desk\",\"args\":{\"window\":\"$w\"}}" | field "$1"; }
  check wait_for 10 eval '[[ "$(desk agents)" == "[\"codex\"]" ]]' || { echo "codex_task: the app doesn't keep the Shelf task's agent"; desk agents; return 1; }
  kanna task start $(tid 1) >/dev/null || { echo "codex_task: the task didn't start"; return 1; }
  check wait_for 10 shows "Codex task" "RUN_DONE 0" || { echo "codex_task: the first message didn't run"; kanna read "Codex task"; return 1; }
  spaceless "Codex task" "args: -c approval_policy=\"never\" -c sandbox_mode=\"danger-full-access\" You're a task's agent in Kanna (terminal $(pane "Codex task" id)), in your task's worktree. Your task: run git branch -m codex-mock-work --remote unix://" || { echo "codex_task: codex wasn't started as a task's agent"; kanna read "Codex task"; return 1; }
  folder="$(pane "Codex task" cwd)"
  check test "$(git -C "$folder" branch --show-current)" == codex-mock-work || { echo "codex_task: the branch wasn't renamed"; git -C "$folder" branch; return 1; }
  check wait_for 10 is "Codex task" status idle || { echo "codex_task: not idle after its turn"; pane "Codex task" status; return 1; }
  kanna send "Codex task" "work 3" && check wait_for 5 is "Codex task" status working || { echo "codex_task: not working on kanna send"; return 1; }
  check wait_for 10 is "Codex task" status idle && shows "Codex task" WORK_DONE || { echo "codex_task: not idle after kanna send's turn"; return 1; }
  kanna send "Codex task" ask && check wait_for 5 is "Codex task" status needs-you || { echo "codex_task: not needs you at codex's question"; kanna read "Codex task"; return 1; }
  kanna send-key "Codex task" return && check wait_for 10 shows "Codex task" TURN_DONE && check wait_for 10 is "Codex task" status idle || { echo "codex_task: the answer didn't go through"; return 1; }
  [[ "$(kanna task pick $(tid 1))" == "moved $(sid 1) to the Desk: "* ]] || { echo "codex_task: the task didn't move to the Shelf"; return 1; }
  check wait_for 10 eval '[[ "$(desk tasks.0.agent)" == codex ]]' || { echo "codex_task: the app doesn't keep the Shelf task's agent"; desk tasks; return 1; }
  in_repo task list | placed | grep -qE "^[^ ]+ +Codex task +Desk +idle +idle <1m$" || { echo "codex_task: task list names the default agent"; in_repo task list; return 1; }
  kanna task done $(tid 1) >/dev/null || { echo "codex_task: done failed"; return 1; }
  check wait_for 10 eval '! kanna workspace list --all --json | grep -q "\"Codex task\""' || { echo "codex_task: the agent outlived done"; return 1; }
  check test ! -e "$KANNA_STATE_DIR/owned" || { echo "codex_task: a repo's tasks.agent ran a command"; return 1; }
}

scenario planner_choice M4
planner_choice() {
  local fake="$KANNA_STATE_DIR/fake" repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/local/repo"
  mkdir -p "$fake" "$repo" && ln -s "$repo_root/tools/mock-agent/mock-agent" "$fake/claude" && ln -s "$repo_root/tools/mock-agent/mock-agent" "$fake/codex" || { echo "planner_choice line $LINENO"; return 1; }
  git -C "$repo" init -q -b main && git -C "$repo" -c user.email=e@e -c user.name=e commit -q --allow-empty -m first || { echo "planner_choice line $LINENO"; return 1; }
  repo="$(cd "$repo" && pwd -P)"
  local mine="$KANNA_AGENTS_HOME/.kanna-v4/config.json"
  local kept; kept="$(jq 'del(.agents)' "$mine")" && printf '%s\n' "$kept" >"$mine" || { echo "planner_choice line $LINENO"; return 1; }
  KANNA_PLANNING_AGENTS="$fake/claude $fake/codex" start_daemon || { echo "planner_choice line $LINENO"; return 1; }
  env -u KANNA_NO_INITIAL_WINDOW KANNA_START_DIR="$repo" "$app" --bg >>"$out/app.log" 2>&1 &
  app_pid=$!
  wait_for 10 app_attached || { echo "the app did not attach"; return 1; }
  desk() { raw "{\"id\":1,\"cmd\":\"debug.desk\",\"args\":{\"window\":\"$2\"}}" | field "$1"; }
  check wait_for 10 eval '[[ "$(desk lead d1)" == term-* ]]' || { echo "planner_choice: no planning terminal"; kanna workspace list --all; return 1; }
  local planner; planner="$(desk lead d1)"
  check wait_for 10 shows "$planner" "Choose an agent for planning and task creation" || { echo "planner_choice: the first Desk didn't ask which agent"; kanna read "$planner"; return 1; }
  check shows "$planner" "1  claude" && check shows "$planner" "2  codex" || { kanna read "$planner"; return 1; }
  ! shows "$planner" "Folder, repo or name" || { echo "planner_choice: a Desk on a repo asked where"; return 1; }
  kanna send "$planner" 2 >/dev/null || { echo "planner_choice line $LINENO"; return 1; }
  check wait_for 5 shows "$planner" "codex plans repo from now on" || { kanna read "$planner"; return 1; }
  check wait_for 5 spaceless "$planner" "Let Kanna's agents work without permission prompts?" || { echo "planner_choice: the first Desk didn't ask about permission prompts"; kanna read "$planner"; return 1; }
  ! shows "$planner" "args:" || { echo "planner_choice: the agent started before the question was answered"; return 1; }
  kanna send "$planner" y >/dev/null || { echo "planner_choice line $LINENO"; return 1; }
  check wait_for 5 spaceless "$planner" "Kanna's agents work without permission prompts from now on" || { kanna read "$planner"; return 1; }
  check wait_for 10 spaceless "$planner" "args: -c approval_policy=\"never\" -c sandbox_mode=\"danger-full-access\" -c model_auto_compact_token_limit=300000 You are the Kanna planning agent. --remote unix://" || { echo "planner_choice: codex didn't start as the planner"; kanna read "$planner"; return 1; }
  check grep -Eq '"prompts" ?: "skip"' "$mine" && check grep -Eq '"runners" ?: 0' "$mine" || { echo "planner_choice: the answer wasn't saved with the file's other keys"; cat "$mine"; return 1; }
  check grep -Eq '"agent" ?: "codex"' "$repo/.kanna/config.json" || { cat "$repo/.kanna/config.json"; return 1; }
  kanna send "$planner" exit >/dev/null || { echo "planner_choice line $LINENO"; return 1; }
  check wait_for 5 shows "$planner" "The planning agent quit. Start it again:" || { kanna read "$planner"; return 1; }
  check is "$planner" state running || { echo "planner_choice: quitting the agent ended the planning terminal"; return 1; }
  local session; session="$(kanna read "$planner" | tr -d '\r\n' | grep -oE 'codex resume [0-9a-f-]{36}' | head -1 | grep -oE '[0-9a-f-]{36}$')"
  [[ -n "$session" ]] || { echo "planner_choice: codex didn't say its session"; kanna read "$planner"; return 1; }
  kanna read "$planner" | tr -d ' \r\n' | grep -q "Startitagain:.*resume'$session'" || { echo "planner_choice: the way to start it again isn't its session"; kanna read "$planner"; return 1; }
  close_desk d1 || { echo "planner_choice line $LINENO"; return 1; }
  local opened w; opened="$(cd / && kanna "$repo")" && [[ "$opened" =~ ^opened\ (d[0-9]+) ]] || { echo "planner_choice line $LINENO: $opened"; return 1; }
  w="${BASH_REMATCH[1]}"
  check wait_for 10 eval '[[ "$(desk lead "$w")" == term-* ]]' || { echo "planner_choice: the next Desk has no planning terminal"; return 1; }
  planner="$(desk lead "$w")"
  check wait_for 10 shows "$planner" "^resumed $session" || { echo "planner_choice: the next Desk didn't come back to the project's planner"; kanna read "$planner"; return 1; }
  spaceless "$planner" "Back to repo's planning conversation." && ! spaceless "$planner" "You are the Kanna planning agent." || { echo "planner_choice: the next Desk's planner was told again"; kanna read "$planner"; return 1; }
  ! shows "$planner" "Choose an agent" || { echo "planner_choice: the next Desk asked again"; return 1; }
  ! spaceless "$planner" "permission prompts?" || { echo "planner_choice: the next Desk asked about permission prompts again"; return 1; }
  key cmd+n
  check wait_for 10 eval '[[ "$(desk lead d3)" == term-* ]]' || { echo "planner_choice: ⌘N opened no Desk"; kanna workspace list --all; return 1; }
  planner="$(desk lead d3)"
  check wait_for 10 shows "$planner" "Folder, repo, name or number \[1\]:" || { echo "planner_choice: a Desk in ~ didn't ask where"; kanna read "$planner"; return 1; }
  local typo="${repo%?}q${repo: -1}" keys=() i
  for ((i = 0; i < ${#typo}; i++)); do keys+=("${typo:i:1}"); done
  kanna send-key "$planner" "${keys[@]}" left backspace >/dev/null || { echo "planner_choice line $LINENO"; return 1; }
  check wait_for 5 eval '[[ "$(kanna read "$planner" | tr -d "\n")" == *"Folder, repo, name or number [1]: $repo" ]]' || { echo "planner_choice: ← and Backspace didn't fix the answer"; kanna read "$planner"; return 1; }
  ! kanna read "$planner" | tr -d '\n' | grep -qF '^[[' || { echo "planner_choice: the prompt printed raw escapes"; kanna read "$planner"; return 1; }
  kanna send-key "$planner" return >/dev/null || { echo "planner_choice line $LINENO"; return 1; }
  check wait_for 10 eval '[[ "$(desk header d3)" == "Planning · "*"${repo#/private} · main" ]]' || { echo "planner_choice: the Desk didn't follow to the folder"; desk header d3; return 1; }
  check wait_for 10 spaceless "$planner" "args: -c approval_policy=\"never\" -c sandbox_mode=\"danger-full-access\" -c model_auto_compact_token_limit=300000 You are the Kanna planning agent. --remote unix://" || { echo "planner_choice: the Desk didn't start the folder's planner"; kanna read "$planner"; return 1; }
  spaceless "$planner" "The planner in another window is in repo's planning conversation, so this one starts a new one." || { echo "planner_choice: a second Desk on the project didn't say why it starts a new conversation"; kanna read "$planner"; return 1; }
}

scenario real_agent_planners M4
real_agent_planners() {
  local claude="${KANNA_E2E_CLAUDE:-$(command -v claude)}" codex="${KANNA_E2E_CODEX:-$(command -v codex)}"
  [[ -x "$claude" ]] || { echo "real_agent_planners: claude isn't installed (or set KANNA_E2E_CLAUDE)"; return 1; }
  [[ -x "$codex" ]] || { echo "real_agent_planners: codex isn't installed (or set KANNA_E2E_CODEX)"; return 1; }
  local agents="$KANNA_STATE_DIR/agents" repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/local/repo" harness="$repo_root/tools/agent-harness"
  mkdir -p "$agents" "$repo" && git -C "$repo" init -q -b main && git -C "$repo" -c user.email=e@e -c user.name=e commit -q --allow-empty -m first || { echo "real_agent_planners line $LINENO"; return 1; }
  repo="$(cd "$repo" && pwd -P)"
  python3 -I "$harness/mock_server.py" --log "$agents/mock.jsonl" >"$agents/port" 2>"$agents/mock.log" &
  check wait_for 10 eval '[[ -s "$agents/port" ]]' || { echo "real_agent_planners: the mock model didn't start"; return 1; }
  local port agent real; port="$(cat "$agents/port")"
  for agent in claude codex; do
    [[ $agent == claude ]] && real="$claude" || real="$codex"
    python3 -I "$harness/isolate.py" --agent $agent --real "$real" --home "$agents/$agent-home" --port "$port" --trust "$repo" --out "$agents/bin/$agent" || { echo "real_agent_planners line $LINENO"; return 1; }
  done
  told() { python3 -c 'import json, sys
lines = [json.loads(l) for l in open(sys.argv[1])]
print(sum(1 for l in lines if l.get("turn") and l["path"].startswith(sys.argv[2]) and any(h.rstrip().endswith("You are the Kanna planning agent.") for h in l["history"])))' "$agents/mock.jsonl" "$1"; }
  KANNA_PLANNING_AGENTS="$agents/bin/claude $agents/bin/codex" start_daemon || { echo "real_agent_planners line $LINENO"; return 1; }
  env -u KANNA_NO_INITIAL_WINDOW KANNA_START_DIR="$repo" "$app" --bg >>"$out/app.log" 2>&1 &
  app_pid=$!
  wait_for 10 app_attached || { echo "the app did not attach"; return 1; }
  desk() { raw "{\"id\":1,\"cmd\":\"debug.desk\",\"args\":{\"window\":\"$2\"}}" | field "$1"; }
  local w=d1 choice path planner opened
  for agent in claude codex; do
    [[ $agent == claude ]] && choice=1 path=/v1/messages || choice=2 path=/v1/responses
    check wait_for 10 eval '[[ "$(desk lead "$w")" == term-* ]]' || { echo "real_agent_planners: no planning terminal"; kanna workspace list --all; return 1; }
    planner="$(desk lead "$w")"
    check wait_for 10 shows "$planner" "Choose \[1\]:" || { kanna read "$planner"; return 1; }
    kanna send "$planner" "$choice" >/dev/null && check wait_for 5 shows "$planner" "$agent plans .* from now on" || { echo "real_agent_planners line $LINENO"; kanna read "$planner"; return 1; }
    check wait_for 60 eval '[[ "$(told "$path")" -ge 1 ]]' || { echo "real_agent_planners: $agent wasn't told it's the planning agent"; kanna read "$planner"; tail -3 "$agents/mock.jsonl" | cut -c1-300; return 1; }
    check wait_for 30 shows "$planner" "Agent status probe" || { echo "real_agent_planners: $agent didn't show the mock's answer"; kanna read "$planner"; return 1; }
    close_desk "$w" && rm "$repo/.kanna/config.json" || { echo "real_agent_planners line $LINENO"; return 1; }
    opened="$(cd / && kanna "$repo")" && [[ "$opened" =~ ^opened\ (d[0-9]+) ]] || { echo "real_agent_planners line $LINENO: $opened"; return 1; }
    w="${BASH_REMATCH[1]}"
  done
  stop_agents
}

scenario planner_resumes M4
planner_resumes() {
  local claude="${KANNA_E2E_CLAUDE:-$(command -v claude)}" codex="${KANNA_E2E_CODEX:-$(command -v codex)}"
  [[ -x "$claude" ]] || { echo "planner_resumes: claude isn't installed (or set KANNA_E2E_CLAUDE)"; return 1; }
  [[ -x "$codex" ]] || { echo "planner_resumes: codex isn't installed (or set KANNA_E2E_CODEX)"; return 1; }
  local agents="$KANNA_STATE_DIR/agents" repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/local/repo" harness="$repo_root/tools/agent-harness"
  mkdir -p "$agents" "$repo/.kanna" && git -C "$repo" init -q -b main && git -C "$repo" -c user.email=e@e -c user.name=e commit -q --allow-empty -m first || { echo "planner_resumes line $LINENO"; return 1; }
  repo="$(cd "$repo" && pwd -P)"
  python3 -I "$harness/mock_server.py" --log "$agents/mock.jsonl" >"$agents/port" 2>"$agents/mock.log" &
  check wait_for 10 eval '[[ -s "$agents/port" ]]' || { echo "planner_resumes: the mock model didn't start"; return 1; }
  local port agent real; port="$(cat "$agents/port")"
  for agent in claude codex; do
    [[ $agent == claude ]] && real="$claude" || real="$codex"
    python3 -I "$harness/isolate.py" --agent $agent --real "$real" --home "$agents/$agent-home" --port "$port" --trust "$repo" --out "$agents/bin/$agent" || { echo "planner_resumes line $LINENO"; return 1; }
  done
  asked() { python3 -c 'import json, sys
lines = [json.loads(l) for l in open(sys.argv[1])]
print(sum(1 for l in lines if l.get("turn") and l["path"].startswith(sys.argv[2]) and sys.argv[3] in l["prompt"] and (len(sys.argv) < 5 or any(sys.argv[4] in h for h in l["history"]))))' "$agents/mock.jsonl" "$@"; }
  KANNA_PLANNING_AGENTS="$agents/bin/claude $agents/bin/codex" CODEX_HOME="$agents/codex-home/.codex" start_daemon && start_app || { echo "planner_resumes line $LINENO"; return 1; }
  desk() { raw "{\"id\":1,\"cmd\":\"debug.desk\",\"args\":{\"window\":\"$2\"}}" | field "$1"; }
  windows() { app_view | python3 -c 'import json, sys; print(" ".join(w["id"] for w in json.load(sys.stdin)["windows"]))'; }
  local role="You are the Kanna planning agent." path w planner old opened note how n
  for agent in claude codex; do
    [[ $agent == claude ]] && path=/v1/messages || path=/v1/responses
    printf '{"version": 1, "planning": {"agent": "%s"}}\n' "$agent" >"$repo/.kanna/config.json"
    opened="$(cd / && kanna "$repo")" && [[ "$opened" =~ ^opened\ (d[0-9]+) ]] || { echo "planner_resumes line $LINENO: $opened"; return 1; }
    w="${BASH_REMATCH[1]}"
    check wait_for 10 eval '[[ "$(desk lead "$w")" == term-* ]]' || { echo "planner_resumes: no planning terminal"; kanna workspace list --all; return 1; }
    planner="$(desk lead "$w")"
    check wait_for 60 eval '[[ "$(asked "$path" "$role")" == 1 ]]' || { echo "planner_resumes: $agent wasn't told it's the planning agent"; kanna read "$planner"; return 1; }
    check wait_for 30 shows "$planner" "Agent status probe" || { echo "planner_resumes: $agent didn't answer"; kanna read "$planner"; return 1; }
    note="PLANNER_NOTE $agent"
    kanna send "$planner" "$note" >/dev/null && check wait_for 60 eval '[[ "$(asked "$path" "$note" "$role")" -ge 1 ]]' || { echo "planner_resumes: $agent didn't take the note"; kanna read "$planner"; return 1; }
    sleep 3
    for how in closed restarted "a new Desk"; do
      old="$planner"
      case $how in
        closed) kanna close "$planner" >/dev/null || { echo "planner_resumes line $LINENO"; return 1; } ;;
        restarted) kanna restart "$planner" >/dev/null || { echo "planner_resumes line $LINENO"; return 1; } ;;
        *)
          close_desk "$w" || { echo "planner_resumes line $LINENO"; return 1; }
          opened="$(cd / && kanna "$repo")" && [[ "$opened" =~ ^opened\ (d[0-9]+) ]] || { echo "planner_resumes line $LINENO: $opened"; return 1; }
          w="${BASH_REMATCH[1]}" ;;
      esac
      check wait_for 10 eval '[[ "$(desk lead "$w")" == term-* ]] && { [[ $how == restarted ]] || [[ "$(desk lead "$w")" != "$old" ]]; }' || { echo "planner_resumes: no planning terminal after it was $how"; kanna workspace list --all; return 1; }
      planner="$(desk lead "$w")"
      check wait_for 60 shows "$planner" "$note" || { echo "planner_resumes: $agent's conversation isn't on screen once $how"; kanna read "$planner"; return 1; }
      sleep 3
      kanna send "$planner" "PLANNER_BACK $agent $how" >/dev/null || { echo "planner_resumes line $LINENO"; return 1; }
      check wait_for 60 eval '[[ "$(asked "$path" "PLANNER_BACK $agent $how" "$note")" -ge 1 ]]' || { echo "planner_resumes: $agent's next message once $how didn't carry its conversation"; kanna read "$planner"; tail -2 "$agents/mock.jsonl" | cut -c1-400; return 1; }
      [[ "$(asked "$path" "$role")" == 1 ]] || { echo "planner_resumes: $agent was told it's the planner again once $how"; return 1; }
    done
    n="$(windows | wc -w)"
    key cmd+n
    check wait_for 10 eval '[[ "$(windows | wc -w)" -gt $n ]]' || { echo "planner_resumes: ⌘N opened no Desk"; return 1; }
    local second; second="$(windows | tr ' ' '\n' | grep -vxF "$w" | tail -1)"
    check wait_for 10 eval '[[ "$(desk lead "$second")" == term-* ]]' || { echo "planner_resumes: the second Desk has no planning terminal"; return 1; }
    check wait_for 10 shows "$(desk lead "$second")" "Folder, repo" || { kanna read "$(desk lead "$second")"; return 1; }
    kanna send "$(desk lead "$second")" "$repo" >/dev/null || { echo "planner_resumes line $LINENO"; return 1; }
    check wait_for 60 eval '[[ "$(asked "$path" "$role")" == 2 ]]' || { echo "planner_resumes: a second window on the project didn't start a new conversation"; kanna read "$(desk lead "$second")"; return 1; }
    close_desk "$second" && close_desk "$w" || { echo "planner_resumes line $LINENO"; return 1; }
  done
  stop_agents
}

scenario planner_starts_past_skills M4
planner_starts_past_skills() {
  local fake="$KANNA_STATE_DIR/agents" repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/local/repo" shipped="$KANNA_STATE_DIR/skills" skill="$KANNA_AGENTS_HOME/.agents/skills/kanna-tasks/SKILL.md"
  mkdir -p "$repo" "$fake/bin" && git -C "$repo" init -q -b main && git -C "$repo" -c user.email=e@e -c user.name=e commit -q --allow-empty -m first || { echo "planner_starts_past_skills line $LINENO"; return 1; }
  repo="$(cd "$repo" && pwd -P)"
  ln -s "$repo_root/tools/mock-agent/mock-agent" "$fake/bin/claude"
  printf '#!/bin/sh\nKANNA_AGENTS_HOME=%s exec %s "$@"\n' "$KANNA_AGENTS_HOME" "$fake/bin/claude" >"$fake/claude" && chmod +x "$fake/claude"
  cp -R "$KANNA_AGENT_SKILLS" "$shipped" || { echo "planner_starts_past_skills line $LINENO"; return 1; }
  KANNA_AGENT_SKILLS="$shipped" KANNA_PLANNING_AGENTS="$fake/claude" start_daemon || { echo "planner_starts_past_skills line $LINENO"; return 1; }
  kanna agents setup >/dev/null || { echo "planner_starts_past_skills line $LINENO"; return 1; }
  echo "a newer line" >>"$shipped/kanna-tasks/SKILL.md"
  check grep -q "this Kanna has newer skills" <(kanna agents) || { kanna agents; return 1; }
  env -u KANNA_NO_INITIAL_WINDOW KANNA_START_DIR="$repo" "$app" --bg >>"$out/app.log" 2>&1 &
  app_pid=$!
  wait_for 10 app_attached || { echo "the app did not attach"; return 1; }
  desk() { raw '{"id":1,"cmd":"debug.desk","args":{"window":"d1"}}' | field "$1"; }
  check wait_for 10 eval '[[ "$(desk lead)" == term-* ]]' || { echo "planner_starts_past_skills: no planning terminal"; kanna workspace list --all; return 1; }
  local planner; planner="$(desk lead)"
  check wait_for 15 spaceless "$planner" "You are the Kanna planning agent." || { echo "planner_starts_past_skills: the planner's agent didn't start with nobody answering"; kanna read "$planner"; return 1; }
  ! shows "$planner" "newer skills" || { echo "planner_starts_past_skills: the planning terminal asked about the skills"; kanna read "$planner"; return 1; }
  check wait_for 10 eval '[[ "$(skills_toast title)" == "This Kanna has newer skills" ]]' || { echo "planner_starts_past_skills: no toast offered the update"; raw '{"id":1,"cmd":"debug.toasts"}'; return 1; }
  check test "$(skills_toast detail)" == "kanna-tasks changed." || { skills_toast detail; return 1; }
  check test "$(skills_toast actions)" == "Later, Update" && check test "$(skills_toast link)" == "Skip this version" || { raw '{"id":1,"cmd":"debug.toasts"}'; return 1; }
  (cd "$repo" && kanna task send planner "mock: say hello") >/dev/null || { echo "planner_starts_past_skills line $LINENO"; return 1; }
  check wait_for 30 spaceless "$planner" "peer: [message from user] mock: say hello" || { echo "planner_starts_past_skills: a message for the planner waited while the update was on offer"; kanna read "$planner"; (cd "$repo" && kanna task messages); return 1; }
  ! grep -q "a newer line" "$skill" || { echo "planner_starts_past_skills: the skills were updated before the answer"; return 1; }
  sleep 9
  check test "$(skills_toast title)" == "This Kanna has newer skills" || { echo "planner_starts_past_skills: the offer faded unanswered"; return 1; }
  skills_picture skills-offer-update
  skills_press Update || { echo "planner_starts_past_skills line $LINENO"; return 1; }
  check wait_for 10 grep -q "a newer line" "$skill" || { echo "planner_starts_past_skills: Update didn't update the skills"; return 1; }
  check wait_for 5 eval '[[ "$(skills_toast title)" == "Updated Kanna'"'"'s skills" ]]' || { raw '{"id":1,"cmd":"debug.toasts"}'; return 1; }
  check grep -q "up to date" <(kanna agents) || { kanna agents; return 1; }
  echo "a line newer still" >>"$shipped/kanna-tasks/SKILL.md"
  kanna agents update >/dev/null || { echo "planner_starts_past_skills line $LINENO"; return 1; }
  sleep 1
  check test "$(skills_toast title)" != "This Kanna has newer skills" || { echo "planner_starts_past_skills: an update made from the CLI was still offered"; return 1; }
}

scenario message_unknown_status M4
message_unknown_status() {
  start_daemon && start_app || { echo "message_unknown_status line $LINENO"; return 1; }
  local repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/local/repo" fake="$KANNA_STATE_DIR/agents"
  mkdir -p "$repo/.kanna" "$fake/bin" && git -C "$repo" init -q -b main && git -C "$repo" -c user.email=e@e -c user.name=e commit -q --allow-empty -m first || { echo "message_unknown_status line $LINENO"; return 1; }
  repo="$(cd "$repo" && pwd -P)"
  ln -s "$repo_root/tools/mock-agent/mock-agent" "$fake/bin/claude"
  ln -s "$repo_root/tools/mock-agent/mock-agent" "$fake/codex"
  printf '#!/bin/sh\nKANNA_AGENTS_HOME=%s exec %s "$@"\n' "$KANNA_AGENTS_HOME" "$fake/bin/claude" >"$fake/claude" && chmod +x "$fake/claude"
  in_repo() { (cd "$repo" && kanna "$@"); }
  local opened; opened="$(cd / && kanna "$repo")" && [[ "$opened" =~ ^opened\ (d[0-9]+) ]] || { echo "message_unknown_status line $LINENO: $opened"; return 1; }
  local window="${BASH_REMATCH[1]}"
  desk() { raw "{\"id\":1,\"cmd\":\"debug.desk\",\"args\":{\"window\":\"$window\"}}" | field "$1"; }
  check wait_for 10 eval '[[ "$(desk lead)" == term-* ]]' || { desk lead; return 1; }
  local planner; planner="$(desk lead)"
  check wait_for 10 shows "$planner" "No agent Kanna knows is installed" || { kanna read "$planner"; return 1; }
  kanna send "$planner" "KANNA_MOCK_REPORTS=0 $fake/claude" >/dev/null || { echo "message_unknown_status line $LINENO"; return 1; }
  check wait_for 10 shows "$planner" "mock-agent:" || { kanna read "$planner"; return 1; }
  check wait_for 10 eval 'kanna status explain "$planner" | grep -q claude' || { kanna status explain "$planner"; return 1; }
  kanna status explain "$planner" | grep -q "^status: none" || { echo "message_unknown_status: the mock reported a status"; kanna status explain "$planner"; return 1; }
  local said; said="$(in_repo task send planner "mock: say hello")"
  [[ "$said" != *warning* ]] || { echo "message_unknown_status: a Claude with no status warned: $said"; return 1; }
  check wait_for 10 shows "$planner" "peer: \[message from user\] mock: say hello" || { echo "message_unknown_status: the message sat with a Claude whose status is unknown"; kanna read "$planner"; in_repo task messages; return 1; }
  check wait_for 5 eval '[[ "$(in_repo task messages planner 2>/dev/null || in_repo task messages)" == *delivered* ]]' || { echo "message_unknown_status: not marked delivered"; in_repo task messages; return 1; }
  kanna send "$planner" "exit" >/dev/null || { echo "message_unknown_status line $LINENO"; return 1; }
  check wait_for 10 eval '! kanna read "$planner" | tail -3 | grep -q "? for shortcuts"' || { kanna read "$planner"; return 1; }
  kanna send "$planner" "KANNA_MOCK_REPORTS=0 $bin/kanna-daemon --codex-remote $KANNA_STATE_DIR $fake/codex" >/dev/null || { echo "message_unknown_status line $LINENO"; return 1; }
  check wait_for 15 eval 'kanna read "$planner" | tail -5 | grep -q "? for shortcuts"' || { kanna read "$planner"; return 1; }
  check wait_for 10 eval 'kanna status explain "$planner" | grep -q codex' || { kanna status explain "$planner"; return 1; }
  said="$(in_repo task send planner "for codex")"
  [[ "$said" != *warning* ]] || { echo "message_unknown_status: a Codex with no status warned: $said"; return 1; }
  check wait_for 10 shows "$planner" "peer: \[message from user\] for codex" || { echo "message_unknown_status: the message sat with a Codex whose status is unknown"; kanna read "$planner"; in_repo task messages; return 1; }
  check wait_for 10 eval '[[ "$(in_repo task messages)" != *waiting* && "$(in_repo task messages)" != *held* ]]' || { echo "message_unknown_status: it left the queue but isn't delivered: $(in_repo task messages)"; return 1; }
}

scenario message_past_the_limit M4
message_past_the_limit() {
  start_daemon && start_app || { echo "message_past_the_limit line $LINENO"; return 1; }
  local repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/local/repo" fake="$KANNA_STATE_DIR/agents"
  mkdir -p "$repo/.kanna" "$fake" && git -C "$repo" init -q -b main && git -C "$repo" -c user.email=e@e -c user.name=e commit -q --allow-empty -m first || { echo "message_past_the_limit line $LINENO"; return 1; }
  ln -s "$repo_root/tools/mock-agent/mock-agent" "$fake/codex"
  repo="$(cd "$repo" && pwd -P)"
  in_repo() { (cd "$repo" && kanna "$@"); }
  machine_runners 1
  task_state() { raw '{"id":1,"cmd":"tasks","args":{"action":"list"}}' | python3 -c 'import json, sys
t = [t for t in json.load(sys.stdin)["shelf"] if t["id"] == sys.argv[1]][0]
print("running" if t.get("running") else "stopped" if t.get("folder") else "waiting", t.get("held") or "-")' "$1"; }
  in_repo task new "Short" "work 1" --agent "$fake/codex" >/dev/null || { echo "message_past_the_limit line $LINENO"; return 1; }
  local short; short="$(tid 1)"
  check wait_for 15 eval '[[ "$(task_state $short)" == stopped* ]]' || { echo "message_past_the_limit: the task didn't run and stop"; return 1; }
  in_repo task new "Long" "work 30" --agent "$fake/codex" >/dev/null || { echo "message_past_the_limit line $LINENO"; return 1; }
  local long; long="$(tid 2)"
  check wait_for 15 eval '[[ "$(task_state $long)" == running* ]]' || { echo "message_past_the_limit: the runner didn't take the long task"; return 1; }
  local term; term="$(task_state $long | cut -d' ' -f2)"
  (cd "$repo" && KANNA_TERMINAL="$term" kanna task send "$short" "from a task") >/dev/null || { echo "message_past_the_limit line $LINENO"; return 1; }
  sleep 4
  check test "$(task_state $short | cut -d' ' -f1)" == stopped || { echo "message_past_the_limit: a task's message passed the limit"; return 1; }
  in_repo task send "$short" "from you" >/dev/null || { echo "message_past_the_limit line $LINENO"; return 1; }
  check wait_for 10 eval '[[ "$(task_state $short)" == running* ]]' || { echo "message_past_the_limit: what you typed waited for a runner"; task_state "$short"; return 1; }
  check test "$(task_state $long | cut -d' ' -f1)" == running || { echo "message_past_the_limit: the long task stopped"; return 1; }
  term="$(task_state $short | cut -d' ' -f2)"
  check wait_for 15 shows "$term" "peer: \[message from user\] from you" || { echo "message_past_the_limit: the task didn't get it"; kanna read "$term"; return 1; }
}

scenario agent_messaging M4
agent_messaging() {
  start_daemon && start_app || { echo "agent_messaging line $LINENO"; return 1; }
  local repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/local/repo" fake="$KANNA_STATE_DIR/agents"
  mkdir -p "$repo/.kanna" "$fake" && git -C "$repo" init -q -b main && git -C "$repo" -c user.email=e@e -c user.name=e commit -q --allow-empty -m first || { echo "agent_messaging line $LINENO"; return 1; }
  ln -s "$repo_root/tools/mock-agent/mock-agent" "$fake/codex"
  repo="$(cd "$repo" && pwd -P)"
  in_repo() { (cd "$repo" && kanna "$@"); }
  machine_runners 1
  task_state() { raw '{"id":1,"cmd":"tasks","args":{"action":"list"}}' | python3 -c 'import json, sys
t = [t for t in json.load(sys.stdin)["shelf"] if t["id"] == sys.argv[1]][0]
print("running" if t.get("running") else "stopped" if t.get("folder") else "waiting", t.get("held") or "-")' "$1"; }
  times() { kanna read "$1" | grep -c -- "$2"; }
  in_repo task new "Busy" "work 4" --agent "$fake/codex" >/dev/null || { echo "agent_messaging line $LINENO"; return 1; }
  local busy; busy="$(tid 1)"
  check wait_for 10 eval '[[ "$(task_state $busy)" == running* ]]' || { echo "agent_messaging: the task didn't run"; return 1; }
  local term; term="$(task_state $busy | cut -d' ' -f2)"
  check wait_for 10 is "$term" status working || { echo "agent_messaging: the task never showed as working"; kanna status explain "$term"; return 1; }
  local said; said="$(in_repo task send "$busy" "hello while busy")"
  [[ "$said" == "queued: $(sid 1) \"Busy\" has it in Codex's queue and reads it once its turn is over" ]] || { echo "agent_messaging: send said: $said"; return 1; }
  sleep 1
  check test "$(times "$term" "hello while busy")" -eq 0 || { echo "agent_messaging: the message was typed mid-turn"; kanna read "$term"; return 1; }
  check wait_for 15 shows "$term" "peer: \[message from user\] hello while busy" || { echo "agent_messaging: the busy task didn't get its message at its turn's end"; kanna read "$term"; return 1; }
  check wait_for 15 eval '[[ "$(task_state $busy)" == stopped* ]]' || { echo "agent_messaging: the task wasn't stopped after the turn its message started"; task_state "$busy"; return 1; }
  check test "$(times "$term" "peer: \[message from user\] hello while busy")" -eq 1 || { echo "agent_messaging: the message came more than once"; kanna read "$term"; return 1; }
  said="$(in_repo task send "$busy" "wake up")"; [[ "$said" == *"is stopped on the Shelf; it starts for it"* || "$said" == "queued: "*"Codex's queue"* ]] || { echo "agent_messaging line $LINENO: $said"; return 1; }
  check wait_for 15 eval '[[ "$(task_state $busy)" == running* ]]' || { echo "agent_messaging: a message didn't wake the stopped Shelf task"; task_state "$busy"; return 1; }
  term="$(task_state $busy | cut -d' ' -f2)"
  check wait_for 15 shows "$term" "peer: \[message from user\] wake up" || { echo "agent_messaging: the woken task didn't get its message"; kanna read "$term"; return 1; }
  shows "$term" "^resumed " || { echo "agent_messaging: the woken task didn't resume its session"; kanna read "$term"; return 1; }
  check wait_for 15 eval '[[ "$(task_state $busy)" == stopped* ]]' || { echo "agent_messaging: the woken task wasn't stopped again"; return 1; }
  in_repo task new "Other" "work 1" --agent "$fake/codex" >/dev/null || { echo "agent_messaging line $LINENO"; return 1; }
  local other; other="$(tid 2)"
  check wait_for 15 eval '[[ "$(task_state $other)" == stopped* ]]' || { echo "agent_messaging: the second task didn't run and stop"; task_state "$other"; return 1; }
  (cd "$repo" && KANNA_TERMINAL="$term" kanna task send "$other" "from one task to another") >/dev/null || { echo "agent_messaging line $LINENO"; return 1; }
  check wait_for 15 eval '[[ "$(task_state $other)" == running* ]]' || { echo "agent_messaging line $LINENO"; return 1; }
  local oterm; oterm="$(task_state $other | cut -d' ' -f2)"
  check wait_for 15 shows "$oterm" "peer: \[message from $(sid 1) \"Busy\"\] from one task to another" || { echo "agent_messaging: a task's message didn't name it"; kanna read "$oterm"; return 1; }
  check wait_for 15 eval '[[ "$(task_state $other)" == stopped* ]]' || { echo "agent_messaging line $LINENO"; return 1; }
  local opened planner; opened="$(cd / && kanna "$repo")" && [[ "$opened" =~ ^opened\ (d[0-9]+) ]] || { echo "agent_messaging line $LINENO: $opened"; return 1; }
  desk() { raw "{\"id\":1,\"cmd\":\"debug.desk\",\"args\":{\"window\":\"${BASH_REMATCH[1]}\"}}" | field "$1"; }
  check wait_for 10 eval '[[ "$(desk lead)" == term-* ]]' || { desk lead; return 1; }
  planner="$(desk lead)"
  check wait_for 10 shows "$planner" "No agent Kanna knows is installed" || { kanna read "$planner"; return 1; }
  kanna send "$planner" "$bin/kanna-daemon --codex-remote $KANNA_STATE_DIR $fake/codex" >/dev/null || { echo "agent_messaging line $LINENO"; return 1; }
  check wait_for 10 shows "$planner" "mock-agent:" || { kanna read "$planner"; return 1; }
  (cd "$repo" && KANNA_TERMINAL="$oterm" kanna task send planner "I'm done") >/dev/null || { echo "agent_messaging line $LINENO"; return 1; }
  check wait_for 15 shows "$planner" "peer: \[message from $(sid 2) \"Other\"\] I'm done" || { echo "agent_messaging: the planner didn't get the task's message"; kanna read "$planner"; in_repo task messages; return 1; }
  (cd "$repo" && KANNA_TERMINAL="$planner" kanna task send "$busy" "from the planner") >/dev/null || { echo "agent_messaging line $LINENO"; return 1; }
  term="$(task_state $busy | cut -d' ' -f2)"
  check wait_for 20 eval 'term="$(task_state $busy | cut -d" " -f2)"; shows "$term" "peer: \[message from planner\] from the planner"' || { echo "agent_messaging: the task didn't get the planner's message"; kanna read "$term"; return 1; }
  local list
  check wait_for 8 eval 'list="$(in_repo task messages "$busy")"; [[ "$(grep -c delivered <<<"$list")" == 4 ]]' || { echo "agent_messaging: task messages shows: $list"; return 1; }
  [[ "$list" == *"user"*"hello while busy"* ]] || { echo "agent_messaging: task messages shows: $list"; return 1; }
  in_repo task done "$other" >/dev/null || { echo "agent_messaging line $LINENO"; return 1; }
  said="$(in_repo task send "$other" "too late" 2>&1)" && { echo "agent_messaging: a done task took a message"; return 1; }
  [[ "$said" == *"is done, so it takes no messages"* ]] || { echo "agent_messaging: send to a done task said: $said"; return 1; }
  mkdir -p "$fake/bin" && ln -s "$repo_root/tools/mock-agent/mock-agent" "$fake/bin/claude"
  printf '#!/bin/sh\nKANNA_AGENTS_HOME=%s exec %s "$@"\n' "$KANNA_AGENTS_HOME" "$fake/bin/claude" >"$fake/claude" && chmod +x "$fake/claude"
  in_repo task new "Claude" "work 4" --agent "$fake/claude" >/dev/null || { echo "agent_messaging line $LINENO"; return 1; }
  local claude; claude="$(tid 3)"
  check wait_for 15 eval '[[ "$(task_state $claude)" == running* ]]' || { echo "agent_messaging: the claude task didn't run"; task_state "$claude"; return 1; }
  local cterm; cterm="$(task_state $claude | cut -d' ' -f2)"
  in_repo task send "$claude" "over the socket" >/dev/null || { echo "agent_messaging line $LINENO"; return 1; }
  check wait_for 15 shows "$cterm" "peer: \[message from user\] over the socket" || { echo "agent_messaging: the claude task didn't get its message on its socket"; kanna read "$cterm"; tail -5 "$out/daemon.log"; return 1; }
  check test "$(times "$cterm" "over the socket")" -eq 1 || { echo "agent_messaging: the claude task's message was typed too"; kanna read "$cterm"; return 1; }
  check wait_for 15 eval '[[ "$(task_state $claude)" == stopped* ]]' || { echo "agent_messaging: the claude task wasn't stopped after the turn its message started"; task_state "$claude"; return 1; }
  ln -s "$repo_root/tools/mock-agent/mock-agent" "$fake/agy"
  in_repo task new "Agy" "work 1" --agent "$fake/agy" >/dev/null || { echo "agent_messaging line $LINENO"; return 1; }
  said="$(in_repo task send "$(tid 4)" "can you hear me")"
  [[ "$said" == "held: agy can't take messages: only claude and codex can" ]] || { echo "agent_messaging: send to an agy task said: $said"; return 1; }
  waits() { raw '{"id":1,"cmd":"debug.toasts"}' | python3 -c 'import json, sys
print(" ".join(t["about"] + ":" + (t.get("detail") or "") for t in json.load(sys.stdin)["toasts"] if t["title"] == "Messages wait for Agy"))'; }
  check wait_for 15 eval '[[ "$(waits)" == "Agy:agy can'"'"'t take messages: only claude and codex can" ]]' || { echo "agent_messaging: the waiting message raised no toast about the agy task: $(waits)"; return 1; }
  sleep 2
  check test "$(waits)" == "Agy:agy can't take messages: only claude and codex can" || { echo "agent_messaging: the same reason raised another toast: $(waits)"; return 1; }
  check wait_for 15 eval '[[ "$(task_state "$(tid 4)")" == stopped* ]]' || { echo "agent_messaging: the agy task wasn't stopped at its turn's end"; task_state "$(tid 4)"; return 1; }
  sleep 3
  check test "$(task_state "$(tid 4)" | cut -d' ' -f1)" == stopped || { echo "agent_messaging: the agy task was woken for a message it can't take"; return 1; }
  [[ "$(in_repo task messages "$(tid 4)")" == *"waiting  can you hear me"* ]] || { echo "agent_messaging: task messages shows: $(in_repo task messages "$(tid 4)")"; return 1; }
  mkdir -p "$fake/slow" && printf '#!/bin/sh\nKANNA_MOCK_INBOX_DELAY=6 KANNA_AGENTS_HOME=%s exec %s "$@"\n' "$KANNA_AGENTS_HOME" "$fake/bin/claude" >"$fake/slow/claude" && chmod +x "$fake/slow/claude"
  in_repo task new "Slow" "work 1" --agent "$fake/slow/claude" >/dev/null || { echo "agent_messaging line $LINENO"; return 1; }
  local slow sterm; slow="$(tid 5)"
  check wait_for 30 eval '[[ "$(task_state $slow)" == stopped* ]]' || { echo "agent_messaging: the slow claude task didn't run and stop"; task_state "$slow"; return 1; }
  local logged; logged="$(wc -l <"$out/daemon.log")"
  in_repo task send "$slow" "while you start" >/dev/null || { echo "agent_messaging line $LINENO"; return 1; }
  check wait_for 30 eval 'sterm="$(task_state $slow | cut -d" " -f2)"; [[ "$sterm" == term-* ]] && shows "$sterm" "peer: \[message from user\] while you start"' || { echo "agent_messaging: the woken claude task didn't get its message once it made its socket"; tail -5 "$out/daemon.log"; return 1; }
  raw '{"id":1,"cmd":"debug.toasts"}' | grep -q "Messages wait for Slow" && { echo "agent_messaging: a claude still starting raised a toast"; return 1; }
  ! tail -n +"$((logged + 1))" "$out/daemon.log" | grep -q "messages for $sterm wait" || { echo "agent_messaging: a claude still starting was warned about"; return 1; }
  machine_runners 0
  in_repo task new "Parked" "park" --agent "$fake/claude" >/dev/null || { echo "agent_messaging line $LINENO"; return 1; }
  local parked pterm; parked="$(tid 6)"
  local picked; picked="$(in_repo task pick "$parked" 2>&1)" || { echo "agent_messaging: pick said: $picked"; return 1; }
  on_desk() { raw '{"id":1,"cmd":"tasks","args":{"action":"list"}}' | python3 -c 'import json, sys
print(next((t.get("pane") or "-" for t in json.load(sys.stdin)["desk"] if t["id"] == sys.argv[1]), "-"))' "$1"; }
  check wait_for 15 eval 'pterm="$(on_desk $parked)"; [[ "$pterm" == term-* ]] && shows "$pterm" "^PARKED "' || { echo "agent_messaging: the claude task didn't park its conversation (pick said: $picked)"; raw '{"id":1,"cmd":"tasks","args":{"action":"list"}}' | python3 -c 'import json, sys; l = json.load(sys.stdin); print([(t["id"], t.get("pane"), t.get("running")) for t in l["desk"] + l["shelf"]])'; [[ "$pterm" == term-* ]] && kanna read "$pterm"; return 1; }
  in_repo task send "$parked" "to the job" >/dev/null || { echo "agent_messaging line $LINENO"; return 1; }
  check wait_for 15 shows "$pterm" "peer: \[message from user\] to the job" || { echo "agent_messaging: a parked claude's message didn't reach the job running its conversation"; kanna read "$pterm"; tail -5 "$out/daemon.log"; return 1; }
  kanna send "$pterm" "unpark" >/dev/null && check wait_for 10 shows "$pterm" "^UNPARKED" || { echo "agent_messaging line $LINENO"; return 1; }
  kanna send "$pterm" "park nojob" >/dev/null && check wait_for 10 eval '[[ "$(times "$pterm" "^PARKED ")" == 2 ]]' || { echo "agent_messaging line $LINENO"; kanna read "$pterm"; return 1; }
  in_repo task send "$parked" "nobody home" >/dev/null || { echo "agent_messaging line $LINENO"; return 1; }
  parkwaits() { raw '{"id":1,"cmd":"debug.toasts"}' | python3 -c 'import json, sys
print(" ".join(t.get("detail") or "" for t in json.load(sys.stdin)["toasts"] if t["title"] == "Messages wait for Parked"))'; }
  check wait_for 20 eval '[[ "$(parkwaits)" == *"moved its conversation into background job "*", and no running Claude in "*" has it"* ]]' || { echo "agent_messaging: a parked claude with no job raised no toast: $(parkwaits)"; return 1; }
  check test "$(times "$pterm" "nobody home")" -eq 0 || { echo "agent_messaging: a parked claude's message went somewhere"; kanna read "$pterm"; return 1; }
  [[ "$(in_repo task messages "$parked")" == *"held       nobody home"*"moved its conversation into background job "* ]] || { echo "agent_messaging: task messages shows: $(in_repo task messages "$parked")"; return 1; }
}

scenario cross_project_messages M4
cross_project_messages() {
  start_daemon && start_app || { echo "cross_project_messages line $LINENO"; return 1; }
  local stays="$KANNA_AGENTS_HOME/.kanna-v4/repos/local/stays" tabo="$KANNA_AGENTS_HOME/.kanna-v4/repos/local/tabo" fake="$KANNA_STATE_DIR/agents"
  mkdir -p "$stays" "$tabo" "$fake/bin" || { echo "cross_project_messages line $LINENO"; return 1; }
  for repo in "$stays" "$tabo"; do git -C "$repo" init -q -b main && git -C "$repo" -c user.email=e@e -c user.name=e commit -q --allow-empty -m "first of ${repo##*/}" || { echo "cross_project_messages line $LINENO"; return 1; }; done
  stays="$(cd "$stays" && pwd -P)"; tabo="$(cd "$tabo" && pwd -P)"
  ln -s "$repo_root/tools/mock-agent/mock-agent" "$fake/bin/claude"
  printf '#!/bin/sh\nKANNA_AGENTS_HOME=%s exec %s "$@"\n' "$KANNA_AGENTS_HOME" "$fake/bin/claude" >"$fake/claude" && chmod +x "$fake/claude" || { echo "cross_project_messages line $LINENO"; return 1; }
  task_pane() { raw '{"id":1,"cmd":"tasks","args":{"action":"list"}}' | python3 -c 'import json, sys
l = json.load(sys.stdin)
print(next((t.get("held") or t.get("pane") or "-" for t in l["shelf"] + l["desk"] if t["id"] == sys.argv[1]), "-"))' "$1"; }
  local said
  joined() { kanna read "$1" | tr -d '\r\n' | grep -q -- "$2"; }
  said="$(cd "$stays" && kanna task send planner:nowhere "hello" 2>&1)" && { echo "cross_project_messages: a message to an unknown project was taken: $said"; return 1; }
  [[ "$said" == *"no project called nowhere on any of your machines"* ]] || { echo "cross_project_messages: send to an unknown project said: $said"; return 1; }
  (cd "$stays" && kanna task new "Asker" "work 1" --agent "$fake/claude") >/dev/null || { echo "cross_project_messages line $LINENO"; return 1; }
  local asker aterm; asker="$(tid 1)"
  kanna task start "$asker" >/dev/null || { echo "cross_project_messages line $LINENO"; return 1; }
  check wait_for 15 eval 'aterm="$(task_pane $asker)"; [[ "$aterm" == term-* ]]' || { echo "cross_project_messages: the asking task has no pane"; return 1; }
  check wait_for 15 shows "$aterm" "mock-agent:" || { echo "cross_project_messages: the asking task's agent didn't start"; kanna read "$aterm"; return 1; }
  (cd "$tabo" && kanna task new "Deployer" "just here") >/dev/null || { echo "cross_project_messages line $LINENO"; return 1; }
  said="$(cd "$stays" && KANNA_TERMINAL="$aterm" kanna task send planner:tabo "deploy before you open" 2>&1)" || { echo "cross_project_messages: send with tabo's planner closed: $said"; return 1; }
  [[ "$said" == "waiting: no planner is open for tabo"*"; it reads it when one opens" ]] || { echo "cross_project_messages: send with tabo's planner closed said: $said"; return 1; }
  local opened planner; opened="$(cd / && kanna "$tabo")" && [[ "$opened" =~ ^opened\ (d[0-9]+) ]] || { echo "cross_project_messages line $LINENO: $opened"; return 1; }
  check wait_for 10 eval 'planner="$(raw "{\"id\":1,\"cmd\":\"debug.desk\",\"args\":{\"window\":\"${BASH_REMATCH[1]}\"}}" | field lead)"; [[ "$planner" == term-* ]]' || { echo "cross_project_messages: tabo's Desk has no planner"; return 1; }
  check wait_for 10 shows "$planner" "No agent Kanna knows is installed" || { kanna read "$planner"; return 1; }
  kanna send "$planner" "$fake/claude --dangerously-skip-permissions" >/dev/null || { echo "cross_project_messages line $LINENO"; return 1; }
  check wait_for 10 shows "$planner" "mock-agent:" || { kanna read "$planner"; return 1; }
  check wait_for 20 joined "$planner" "peer: \[message from $(sid 1) \"Asker\" in stays\] deploy before you open" || { echo "cross_project_messages: tabo's planner didn't get the message that waited for it, naming stays"; kanna read "$planner"; return 1; }
  check wait_for 10 is "$planner" status working || { echo "cross_project_messages: tabo's planner didn't start a turn on the message that waited for it"; kanna status explain "$planner"; return 1; }
  check wait_for 10 is "$planner" status idle || { echo "cross_project_messages: tabo's planner didn't go back to its prompt"; kanna read "$planner"; return 1; }
  said="$(cd "$stays" && KANNA_TERMINAL="$aterm" kanna task send planner:tabo "deploy now" 2>&1)" || { echo "cross_project_messages: send to tabo's open planner: $said"; return 1; }
  [[ "$said" == "delivered: tabo's planner has read it" ]] || { echo "cross_project_messages: send to tabo's idle planner said: $said"; return 1; }
  check wait_for 10 joined "$planner" "peer: \[message from $(sid 1) \"Asker\" in stays\] deploy now" || { kanna read "$planner"; return 1; }
  local mine theirs
  mine="$(cd "$stays" && kanna task messages "$asker")"
  [[ "$(grep -c "planner:tabo  delivered" <<<"$mine")" == 2 ]] || { echo "cross_project_messages: the sender's task messages: $mine"; return 1; }
  theirs="$(cd "$tabo" && KANNA_TERMINAL="$planner" kanna task messages)"
  [[ "$theirs" == *"$(sid 1) in stays"*"planner"*"delivered"*"deploy now"* ]] || { echo "cross_project_messages: tabo's task messages: $theirs"; return 1; }
  said="$(cd "$tabo" && KANNA_TERMINAL="$planner" kanna task send "$asker" "deploying" 2>&1)" || { echo "cross_project_messages: the planner's answer: $said"; return 1; }
  check wait_for 15 eval 'aterm="$(task_pane $asker)"; joined "$aterm" "peer: \[message from planner:tabo\] deploying"' || { echo "cross_project_messages: the asking task didn't get tabo's answer as planner:tabo"; kanna read "$aterm"; return 1; }
}

scenario parked_claude M4
parked_claude() {
  start_daemon && start_app || { echo "parked_claude line $LINENO"; return 1; }
  local repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/local/repo" fake="$KANNA_STATE_DIR/agents"
  mkdir -p "$repo/.kanna" "$fake/bin" && git -C "$repo" init -q -b main && git -C "$repo" -c user.email=e@e -c user.name=e commit -q --allow-empty -m first || { echo "parked_claude line $LINENO"; return 1; }
  repo="$(cd "$repo" && pwd -P)"
  ln -s "$repo_root/tools/mock-agent/mock-agent" "$fake/bin/claude"
  printf '#!/bin/sh\nKANNA_AGENTS_HOME=%s exec %s "$@"\n' "$KANNA_AGENTS_HOME" "$fake/bin/claude" >"$fake/claude" && chmod +x "$fake/claude"
  in_repo() { (cd "$repo" && kanna "$@"); }
  task_state() { raw '{"id":1,"cmd":"tasks","args":{"action":"list"}}' | python3 -c 'import json, sys
t = [t for t in json.load(sys.stdin)["shelf"] if t["id"] == sys.argv[1]][0]
print("running" if t.get("running") else "stopped" if t.get("folder") else "waiting", t.get("held") or "-")' "$1"; }
  kept() { sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select json_extract(doc, '$.session') from tasks where id = '$1'"; }
  bg_entries() { grep -l '"kind": "bg"' "$KANNA_AGENTS_HOME/.claude/sessions/"*.json 2>/dev/null | wc -l | tr -d ' '; }
  machine_runners 1
  in_repo task new "Parked" "park busy" --agent "$fake/claude" >/dev/null || { echo "parked_claude line $LINENO"; return 1; }
  local t term job; t="$(tid 1)"
  check wait_for 15 eval 'term="$(task_state $t | cut -d" " -f2)"; [[ "$term" == term-* ]] && shows "$term" "^PARKED "' || { echo "parked_claude: the task didn't park its conversation"; task_state "$t"; return 1; }
  job="$(kanna read "$term" | sed -n 's/^PARKED //p' | head -1)"
  check wait_for 10 is "$term" status working || { echo "parked_claude: a busy job didn't show its task as working"; kanna status explain "$term"; return 1; }
  [[ "$(kanna status explain "$term")" == *"parked: background job $job (pid "*"runs its conversation: busy"* ]] || { echo "parked_claude: status explain says: $(kanna status explain "$term")"; return 1; }
  check wait_for 5 eval '[[ "$(kept $t)" == "$job"-* ]]' || { echo "parked_claude: the session kept for resume isn't the job's ($job): $(kept $t)"; return 1; }
  sleep 2
  check test "$(task_state $t | cut -d' ' -f1)" == running || { echo "parked_claude: a runner stopped the task while its job was busy"; return 1; }
  in_repo task send "$t" "mock: background 4" >/dev/null || { echo "parked_claude line $LINENO"; return 1; }
  check wait_for 15 shows "$term" "^BACKGROUND_STARTED" || { echo "parked_claude: the job didn't get its message"; kanna read "$term"; return 1; }
  check wait_for 10 is "$term" status idle || { echo "parked_claude: the job's idle didn't reach its task"; kanna status explain "$term"; return 1; }
  check wait_for 5 grep -q "$t's agent $term ended its turn with background work running, so it waits: sleep 4" "$out/daemon.log" || { echo "parked_claude: the job's background work didn't hold its runner"; tail -5 "$out/daemon.log"; return 1; }
  check test "$(task_state $t | cut -d' ' -f1)" == running || { echo "parked_claude: the task stopped while its job's background work ran"; return 1; }
  check wait_for 30 eval '[[ "$(task_state $t)" == stopped* ]]' || { echo "parked_claude: the job's turn end didn't free its runner"; task_state "$t"; return 1; }
  check wait_for 5 eval '[[ "$(bg_entries)" == 0 ]]' || { echo "parked_claude: the job runs on after its task stopped"; ls "$KANNA_AGENTS_HOME/.claude/sessions"; return 1; }
  grep -q "moved its conversation into background job $job, so the job stops first" "$out/daemon.log" || { echo "parked_claude: the job wasn't stopped by Kanna"; return 1; }
  check test "$(kept $t | cut -c1-8)" == "$job" || { echo "parked_claude: the stop kept $(kept $t), not the job's session"; return 1; }
  machine_runners 0
  in_repo task start "$t" >/dev/null || { echo "parked_claude line $LINENO"; return 1; }
  check wait_for 15 eval 'term="$(task_state $t | cut -d" " -f2)"; [[ "$term" == term-* ]] && shows "$term" "^resumed $job"' || { echo "parked_claude: the start didn't resume the job's session"; [[ "$term" == term-* ]] && kanna read "$term"; return 1; }
  kanna send "$term" "park waiting" >/dev/null || { echo "parked_claude line $LINENO"; return 1; }
  check wait_for 10 shows "$term" "^PARKED " || { echo "parked_claude line $LINENO"; kanna read "$term"; return 1; }
  local again; again="$(kanna read "$term" | sed -n 's/^PARKED //p' | head -1)"
  check wait_for 10 is "$term" status needs-you || { echo "parked_claude: a waiting job didn't show its task as needing you"; kanna status explain "$term"; return 1; }
  check wait_for 5 eval '[[ "$(kept $t)" == "$again"-* ]]' || { echo "parked_claude: moving again didn't replace the session: $(kept $t)"; return 1; }
  in_repo task stop "$t" >/dev/null || { echo "parked_claude line $LINENO"; return 1; }
  check wait_for 15 eval '[[ "$(task_state $t)" == stopped* ]]' || { echo "parked_claude: stop didn't stop it"; task_state "$t"; return 1; }
  check wait_for 5 eval '[[ "$(bg_entries)" == 0 ]]' || { echo "parked_claude: the job runs on after stop"; return 1; }
  check test "$(kept $t | cut -c1-8)" == "$again" || { echo "parked_claude: stop kept $(kept $t)"; return 1; }
}

scenario real_agent_parked M4
real_agent_parked() {
  local claude="${KANNA_E2E_CLAUDE:-$(command -v claude)}"
  [[ -x "$claude" ]] || { echo "real_agent_parked: claude isn't installed (or set KANNA_E2E_CLAUDE)"; return 1; }
  local agents="$KANNA_STATE_DIR/agents" repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/local/repo" harness="$repo_root/tools/agent-harness"
  start_daemon && start_app || { echo "real_agent_parked line $LINENO"; return 1; }
  mkdir -p "$agents" "$repo" && git -C "$repo" init -q -b main && git -C "$repo" -c user.email=e@e -c user.name=e commit -q --allow-empty -m first || { echo "real_agent_parked line $LINENO"; return 1; }
  repo="$(cd "$repo" && pwd -P)"
  python3 -I "$harness/mock_server.py" --log "$agents/mock.jsonl" >"$agents/port" 2>"$agents/mock.log" &
  check wait_for 10 eval '[[ -s "$agents/port" ]]' || { echo "real_agent_parked: the mock model didn't start"; return 1; }
  python3 -I "$harness/isolate.py" --agent claude --real "$claude" --home "$agents/claude-home" --port "$(cat "$agents/port")" --trust "$repo" --out "$agents/bin/claude" --cli "$bin/kanna" || { echo "real_agent_parked line $LINENO"; return 1; }
  local sessions="$agents/claude-home/.claude/sessions"
  explain() { raw "{\"id\":1,\"cmd\":\"status\",\"args\":{\"action\":\"explain\",\"pane\":\"claude task\"}}"; }
  kept() { sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select json_extract(doc, '$.session') from tasks where id = '$1'"; }
  machine_runners 0
  (cd "$repo" && kanna task new "claude task" "PARK_FIRST" --agent "$agents/bin/claude") >/dev/null || { echo "real_agent_parked line $LINENO"; return 1; }
  local id; id="$(tid 1)"
  kanna task start "$id" >/dev/null || { echo "real_agent_parked: the task didn't start"; return 1; }
  check wait_for 60 shows "claude task" "Agent status probe" || { echo "real_agent_parked: claude didn't answer"; kanna read "claude task"; return 1; }
  check wait_for 30 eval '[[ "$(explain | field status)" == idle ]]' || { echo "real_agent_parked: claude didn't go idle"; return 1; }
  local old; old="$(kept "$id")"
  kanna send-key "claude task" left >/dev/null || { echo "real_agent_parked line $LINENO"; return 1; }
  check wait_for 30 eval '[[ "$(explain | python3 -c "import json, sys; print(json.load(sys.stdin)[\"job\"][\"running\"])")" == True ]]' || { echo "real_agent_parked: ← didn't park the conversation"; explain; kanna read "claude task"; return 1; }
  local job new; job="$(explain | field job.id)" new="$(explain | field job.session)"
  [[ "$new" == "$job"* && "$new" != "$old" ]] || { echo "real_agent_parked: the job $job runs session $new (was $old)"; return 1; }
  check test "$(explain | field status)" == idle || { echo "real_agent_parked: the parked claude's status is $(explain | field status)"; explain; return 1; }
  check wait_for 10 eval '[[ "$(kept "$id")" == "$new" ]]' || { echo "real_agent_parked: the session kept is $(kept "$id"), not the job's $new"; return 1; }
  [[ "$(kanna task stop "$id")" == "stopped "*" on the Shelf; "* ]] || { echo "real_agent_parked: the task didn't stop"; return 1; }
  check wait_for 15 is "claude task" state exited || { echo "real_agent_parked: claude is still running"; kanna read "claude task"; return 1; }
  ! grep -ls "\"jobId\":\"$job\"" "$sessions"/*.json >/dev/null || { echo "real_agent_parked: the job runs on after stop"; return 1; }
  grep -q "can't stop background job $job" "$out/daemon.log" && { echo "real_agent_parked: $(grep "can't stop background job $job" "$out/daemon.log")"; return 1; }
  check test "$(kept "$id")" == "$new" || { echo "real_agent_parked: stop kept $(kept "$id")"; return 1; }
  kanna task start "$id" >/dev/null || { echo "real_agent_parked line $LINENO"; return 1; }
  check wait_for 60 eval 'shows "claude task" "PARK_FIRST" && shows "claude task" "Agent status probe"' || { echo "real_agent_parked: the start didn't come back to the conversation"; kanna read "claude task"; return 1; }
  check wait_for 30 eval '[[ "$(pane "claude task" cmd)" == *"--resume '"'"'$new'"'"'"* ]]' || { echo "real_agent_parked: its pane resumes $(pane "claude task" cmd)"; return 1; }
  kanna task stop "$id" >/dev/null
}

scenario agent_too_old M4
agent_too_old() {
  start_daemon && start_app || { echo "agent_too_old line $LINENO"; return 1; }
  local repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/local/repo" fake="$KANNA_STATE_DIR/agents"
  mkdir -p "$repo/.kanna" "$fake/bin" && git -C "$repo" init -q -b main && git -C "$repo" -c user.email=e@e -c user.name=e commit -q --allow-empty -m first || { echo "agent_too_old line $LINENO"; return 1; }
  repo="$(cd "$repo" && pwd -P)"
  sed 's/"KANNA_MOCK_VERSION", "99.0.0"/"KANNA_MOCK_VERSION", "2.1.290"/' "$repo_root/tools/mock-agent/mock-agent" >"$fake/bin/claude" && chmod +x "$fake/bin/claude" || { echo "agent_too_old line $LINENO"; return 1; }
  machine_runners 1
  task_state() { raw '{"id":1,"cmd":"tasks","args":{"action":"list"}}' | python3 -c 'import json, sys
t = [t for t in json.load(sys.stdin)["shelf"] if t["id"] == sys.argv[1]][0]
print("running" if t.get("running") else "stopped" if t.get("folder") else "waiting", t.get("stopped") or "-")' "$1"; }
  (cd "$repo" && kanna task new "Old" "work 30" --agent "$fake/bin/claude") >/dev/null || { echo "agent_too_old line $LINENO"; return 1; }
  check wait_for 20 eval '[[ "$(task_state $(tid 1))" == "stopped too-old" ]]' || { echo "agent_too_old: the old claude's task wasn't stopped as too old: $(task_state $(tid 1))"; return 1; }
  refused() { raw '{"id":1,"cmd":"debug.toasts"}' | python3 -c 'import json, sys
print(" ".join(t.get("detail") or "" for t in json.load(sys.stdin)["toasts"] if t["title"].startswith("Kanna can'"'"'t run")))'; }
  check wait_for 10 eval '[[ "$(refused)" == "claude 2.1.290 is too old for Kanna: it needs 2.1.295 or newer"* ]]' || { echo "agent_too_old: no toast said why: $(refused)"; raw '{"id":1,"cmd":"debug.toasts"}'; return 1; }
  sleep 3
  check test "$(task_state $(tid 1))" == "stopped too-old" || { echo "agent_too_old: a runner started it again"; return 1; }
  kanna open --window new --name plain --cwd "$repo" --cmd "$fake/bin/claude" >/dev/null || { echo "agent_too_old line $LINENO"; return 1; }
  check wait_for 10 is plain status idle || { echo "agent_too_old: the old claude in a plain terminal didn't run with its reports"; kanna status explain plain; return 1; }
  sleep 2
  check test "$(pane plain state)" == running || { echo "agent_too_old: the plain terminal's agent was refused"; return 1; }
}

scenario real_agent_asks M4
real_agent_asks() {
  local logged; logged="$(cat "$out/daemon.log" 2>/dev/null | wc -l)"
  local claude="${KANNA_E2E_CLAUDE:-$(command -v claude)}"
  [[ -x "$claude" ]] || { echo "real_agent_asks: claude isn't installed (or set KANNA_E2E_CLAUDE)"; return 1; }
  local agents="$KANNA_STATE_DIR/agents" repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/local/repo" harness="$repo_root/tools/agent-harness"
  start_daemon && start_app || { echo "real_agent_asks line $LINENO"; return 1; }
  mkdir -p "$agents" "$repo" && git -C "$repo" init -q -b main && git -C "$repo" -c user.email=e@e -c user.name=e commit -q --allow-empty -m first || { echo "real_agent_asks line $LINENO"; return 1; }
  repo="$(cd "$repo" && pwd -P)"
  machine_runners 1
  python3 -I "$harness/mock_server.py" --log "$agents/mock.jsonl" >"$agents/port" 2>"$agents/mock.log" &
  check wait_for 10 eval '[[ -s "$agents/port" ]]' || { echo "real_agent_asks: the mock model didn't start"; return 1; }
  python3 -I "$harness/isolate.py" --agent claude --real "$claude" --home "$agents/claude-home" --port "$(cat "$agents/port")" --trust "$repo" --out "$agents/bin/claude" || { echo "real_agent_asks line $LINENO"; return 1; }
  in_repo() { (cd "$repo" && kanna "$@"); }
  heard() { python3 -c 'import json, sys
print(sum(1 for l in map(json.loads, open(sys.argv[1])) if sys.argv[2] in l.get("last", "") + l.get("prompt", "")))' "$agents/mock.jsonl" "$1"; }
  refused() { python3 -c 'import json, sys
print(sum(1 for l in map(json.loads, open(sys.argv[1])) for r in l.get("results", []) if "rejected" in r or "want to proceed" in r))' "$agents/mock.jsonl"; }
  answered_by_user() { cat "$agents"/claude-home/.claude/projects/*/*.jsonl 2>/dev/null | grep -c "tool use was rejected\|Request interrupted by user"; }
  row() { raw '{"id":1,"cmd":"tasks","args":{"action":"list"}}' | python3 -c 'import json, sys
t = [t for t in json.load(sys.stdin)["shelf"] if t["id"].startswith(sys.argv[1])]
print("none" if not t else "running" if t[0].get("running") else "stopped:" + str(t[0].get("stopped")))' "$1"; }
  local first second third asked="approve Bash: mkdir -p sub/x && cd sub && rm -f x/*" said
  first="$(in_repo task new "claude asks" "ASK_PERMISSION one" --agent "$agents/bin/claude" | sed -n 's/^added \(task-[0-9a-f]*\).*/\1/p')"
  [[ "$first" =~ ^task-[0-9a-f]{4,8}$ ]] || { echo "real_agent_asks: the task wasn't added"; return 1; }
  check wait_for 60 eval '[[ "$(heard "ASK_PERMISSION one")" -ge 1 ]]' || { echo "real_agent_asks: claude's first message didn't reach the mock model"; return 1; }
  check wait_for 30 is "claude asks" status needs-you || { echo "real_agent_asks: claude didn't ask"; kanna read "claude asks"; return 1; }
  second="$(in_repo task new "claude next" "PLAIN_TURN two" --agent "$agents/bin/claude" | sed -n 's/^added \(task-[0-9a-f]*\).*/\1/p')"
  check wait_for 60 eval '[[ "$(heard "PLAIN_TURN two")" -ge 1 ]]' || { echo "real_agent_asks: the next task didn't start on the runner the asking one freed"; tail -5 "$out/daemon.log"; return 1; }
  [[ "$(row "$first")" == running ]] || { echo "real_agent_asks: the asking task was stopped: $(row "$first")"; return 1; }
  shows "claude asks" "Do you want to proceed" || { echo "real_agent_asks: its dialog isn't open any more"; kanna read "claude asks"; return 1; }
  ! tail -n +"$((logged + 1))" "$out/daemon.log" | grep -q "in $(pane "claude asks" id) isn't at rest, so it gets esc" || { echo "real_agent_asks: claude got esc at its prompt"; return 1; }
  [[ "$(in_repo task list)" == *"needs you: $asked"* ]] || { echo "real_agent_asks: task list doesn't say what it asks: $(in_repo task list)"; return 1; }
  [[ "$(in_repo task events "$first")" == *"asking: $asked (it waits with its dialog open for your answer)"* ]] || { echo "real_agent_asks: task events doesn't say what it asks: $(in_repo task events "$first")"; return 1; }
  check wait_for 60 eval '[[ "$(row "$second")" == stopped:finished ]]' || { echo "real_agent_asks: the next task didn't finish: $(row "$second")"; return 1; }
  stop_app; stop_daemon
  start_daemon && start_app || { echo "real_agent_asks line $LINENO"; return 1; }
  check wait_for 10 is "claude asks" status needs-you || { echo "real_agent_asks: after a daemon restart claude isn't asking: $(pane "claude asks" status)"; return 1; }
  sleep 4
  [[ "$(row "$first")" == running ]] && shows "claude asks" "Do you want to proceed" || { echo "real_agent_asks: a daemon restart stopped the agent that asks: $(row "$first")"; kanna read "claude asks"; return 1; }
  sleep 1
  kanna send-key "claude asks" return >/dev/null || { echo "real_agent_asks line $LINENO"; return 1; }
  check wait_for 60 shows "claude asks" "ASK_PERMISSION_DONE" || { echo "real_agent_asks: answered, it didn't carry on"; kanna read "claude asks"; return 1; }
  [[ -n "$(find "$repo/.kanna-worktrees" -maxdepth 3 -path '*/sub/x' -type d | head -1)" ]] || { echo "real_agent_asks: the approved command didn't run"; ls "$repo/.kanna-worktrees"; return 1; }
  check wait_for 60 eval '[[ "$(row "$first")" == stopped:finished ]]' || { echo "real_agent_asks: answered, its turn didn't end as any other: $(row "$first")"; return 1; }
  [[ "$(answered_by_user)" == 0 && "$(refused)" == 0 ]] || { echo "real_agent_asks: claude's transcript says the user refused"; return 1; }
  mkdir -p "$repo/.kanna" && printf '{"shelf": {"asking": 0}}\n' >"$repo/.kanna/config.json" || { echo "real_agent_asks line $LINENO"; return 1; }
  local capped; capped="$(in_repo task new "claude over the cap" "ASK_PERMISSION four" --agent "$agents/bin/claude" | sed -n 's/^added \(task-[0-9a-f]*\).*/\1/p')"
  check wait_for 60 eval '[[ "$(row "$capped")" == stopped:needs-you ]]' || { echo "real_agent_asks: with shelf.asking 0 the asking agent wasn't stopped: $(row "$capped")"; return 1; }
  tail -n +"$((logged + 1))" "$out/daemon.log" | grep -q "past shelf.asking (0)" || { echo "real_agent_asks: the cap wasn't why"; tail -8 "$out/daemon.log"; return 1; }
  [[ "$(answered_by_user)" == 0 ]] || { echo "real_agent_asks: the cap's hang-up answered the dialog"; return 1; }
  rm "$repo/.kanna/config.json"
  third="$(in_repo task new "claude stopped asking" "ASK_PERMISSION three" --agent "$agents/bin/claude" | sed -n 's/^added \(task-[0-9a-f]*\).*/\1/p')"
  check wait_for 60 is "claude stopped asking" status needs-you || { echo "real_agent_asks: the third task didn't ask"; kanna read "claude stopped asking"; return 1; }
  in_repo task stop "$third" >/dev/null || { echo "real_agent_asks line $LINENO"; return 1; }
  check wait_for 20 eval '[[ "$(row "$third")" == stopped:needs-you ]]' || { echo "real_agent_asks: kanna task stop didn't stop it as needs you: $(row "$third")"; return 1; }
  tail -n +"$((logged + 1))" "$out/daemon.log" | grep -q "is asking, and any key would answer it, so it's hung up" || { echo "real_agent_asks: claude wasn't hung up"; tail -8 "$out/daemon.log"; return 1; }
  [[ "$(answered_by_user)" == 0 ]] || { echo "real_agent_asks: the stop answered its dialog"; return 1; }
  [[ "$(in_repo task list)" == *"needs you: $asked"* ]] || { echo "real_agent_asks: a stopped asking task doesn't say what it asked: $(in_repo task list)"; return 1; }
  said="$(in_repo task send "$third" "PEER_NOTE_ASKS")" || { echo "real_agent_asks line $LINENO"; return 1; }
  [[ "$said" == "waiting: Kanna stopped "*" while it was asking the user something; it reads it once the user starts it and answers"* ]] || { echo "real_agent_asks: send said: $said"; return 1; }
  sleep 5
  [[ "$(row "$third")" == stopped:needs-you ]] || { echo "real_agent_asks: a message woke the task stopped while asking: $(row "$third")"; return 1; }
  kanna task pick "$third" >/dev/null || { echo "real_agent_asks: the task didn't move to the Desk"; return 1; }
  check wait_for 60 eval '[[ "$(heard "Kanna stopped you on the Shelf while you were waiting for the user to answer a permission prompt")" -ge 1 ]]' || { echo "real_agent_asks: claude wasn't told Kanna stopped it"; kanna read "claude stopped asking"; return 1; }
  check wait_for 30 shows "claude stopped asking" "Do you want to proceed" || { echo "real_agent_asks: the prompt isn't there to answer on the Desk"; kanna read "claude stopped asking"; return 1; }
  check wait_for 10 is "claude stopped asking" status needs-you || { echo "real_agent_asks: claude on the Desk isn't asking: $(pane "claude stopped asking" status)"; return 1; }
  sleep 1
  kanna send-key "claude stopped asking" return >/dev/null || { echo "real_agent_asks line $LINENO"; return 1; }
  check wait_for 60 shows "claude stopped asking" "ASKED_AGAIN_DONE" || { echo "real_agent_asks: the call didn't run once answered"; kanna read "claude stopped asking"; return 1; }
  check wait_for 60 eval '[[ "$(heard "PEER_NOTE_ASKS")" -ge 1 ]]' || { echo "real_agent_asks: the message waiting for it didn't arrive once it was answered"; return 1; }
  [[ "$(answered_by_user)" == 0 && "$(refused)" == 0 ]] || { echo "real_agent_asks: claude's transcript says the user refused"; return 1; }
}
