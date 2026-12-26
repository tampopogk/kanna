#!/bin/bash
set -u
cd "$(dirname "$0")/../../.." || exit 1
harness="$PWD/tools/agent-harness"
claude_a="${CLAUDE_A:-$(command -v claude)}" claude_b="${CLAUDE_B:-$claude_a}"
codex_a="${CODEX_A:-$(command -v codex)}" codex_b="${CODEX_B:-$codex_a}"
lab="$(cd "$(mktemp -d)" && pwd -P)"
mock=
finish() {
  [[ -z "$mock" ]] || kill "$mock"
  for pid in $(pgrep -f "$lab/"); do
    [[ "$pid" == $$ ]] || kill "$pid" 2>/dev/null
  done
  sleep 1
  rm -rf "$lab"
}
trap finish EXIT
python3 -I -c 'import json, sys
s = json.load(open(sys.argv[1])); s["think_seconds"] = 0.1; s["chunk_seconds"] = 0.02
json.dump(s, open(sys.argv[2], "w"))' "$harness/scenarios/status.json" "$lab/scenario.json"
python3 -I "$harness/mock_server.py" --scenario "$lab/scenario.json" --log "$lab/mock.jsonl" >"$lab/port" &
mock=$!
for _ in $(seq 50); do [[ -s "$lab/port" ]] && break; sleep 0.1; done
port="$(cat "$lab/port")"
[[ -n "$port" ]] || { echo "the mock model didn't start: it needs to listen on 127.0.0.1"; exit 1; }

machine() {
  local home="$lab/$1/Users/$2" repo="$lab/$1/Users/$2/.kanna-v4/repos/team/notes"
  mkdir -p "$repo" && git -C "$repo" init -q -b main
  python3 -I "$harness/isolate.py" --agent claude --real "$3" --home "$home" --port "$port" --trust "$repo" --out "$lab/bin/$1/claude"
  python3 -I "$harness/isolate.py" --agent codex --real "$4" --home "$home" --port "$port" --trust "$repo" --out "$lab/bin/$1/codex"
}
machine a alice "$claude_a" "$codex_a"
machine b bob.smith "$claude_b" "$codex_b"
machine c bob.smith "$claude_b" "$codex_b"
home_a="$lab/a/Users/alice" home_b="$lab/b/Users/bob.smith" home_c="$lab/c/Users/bob.smith"
repo=.kanna-v4/repos/team/notes
failed=0
result() { if [[ "$2" == "$3" ]]; then echo "ok    $1"; else echo "WRONG $1: wanted $3, got $2"; failed=1; fi; }
carried() { python3 -I -c 'import json, sys
for line in open(sys.argv[1]):
    d = json.loads(line)
    if d.get("turn") and sys.argv[2] in d["prompt"]:
        print("yes" if any(sys.argv[3] in h for h in d["history"]) else "no"); break
else: print("no turn")' "$lab/mock.jsonl" "$1" "$2"; }

claude_moves() {
  local id=11111111-2222-4333-8444-555555555555 there back
  folder() { python3 -I -c 'import re, sys; print(re.sub("[^A-Za-z0-9]", "-", sys.argv[1]))' "$1/$repo"; }
  turn() { (cd "$lab/$1/Users/$2/$repo" && "$lab/bin/$1/claude" --dangerously-skip-permissions "${@:3}" </dev/null 2>&1); }
  back="$home_a/.claude/projects/$(folder "$home_a")" there="$home_b/.claude/projects/$(folder "$home_b")"
  turn a alice --session-id $id -p CLAUDE_NOTE >/dev/null
  result "claude without its transcript finds no conversation" "$(turn b bob.smith --resume $id -p CLAUDE_NONE | grep -c 'No conversation found')" 1
  mkdir -p "$there" && cp "$back/$id.jsonl" "$there/"
  turn b bob.smith --resume $id -p CLAUDE_THERE >/dev/null
  result "claude carries on from the transcript alone, unchanged" "$(carried CLAUDE_THERE CLAUDE_NOTE)" yes
  cp "$there/$id.jsonl" "$back/"
  turn a alice --resume $id -p CLAUDE_HOME >/dev/null
  result "claude carries on back home, with the turn from there" "$(carried CLAUDE_HOME CLAUDE_THERE)" yes
  python3 -I -c 'import sys; d = open(sys.argv[1], "rb").read(); open(sys.argv[2], "wb").write(d[:len(d) // 2])' "$back/$id.jsonl" "$there/$id.jsonl"
  turn b bob.smith --resume $id -p CLAUDE_CUT >/dev/null
  result "claude resumes half a transcript, with its end missing and no error" "$(carried CLAUDE_CUT CLAUDE_THERE)" no
}

codex_moves() {
  local rollout id spot
  (cd "$home_a/$repo" && "$lab/bin/a/codex" exec --yolo CODEX_NOTE </dev/null >/dev/null 2>&1)
  rollout="$(cd "$home_a/.codex/sessions" && find . -name 'rollout-*.jsonl')" id="$(basename "$rollout" .jsonl | tail -c 37)"
  for spot in "$home_b" "$home_c"; do
    mkdir -p "$spot/.codex/sessions/$(dirname "$rollout")" && cp "$home_a/.codex/sessions/$rollout" "$spot/.codex/sessions/$rollout"
  done
  python3 -I -c 'import sys
p, old, new = sys.argv[1:]; s = open(p).read()
open(p, "w").write(s.replace("\"cwd\":\"%s\"" % old, "\"cwd\":\"%s\"" % new))' "$home_b/.codex/sessions/$rollout" "$home_a/$repo" "$home_b/$repo"
  echo '[{"do":"wait","s":4},{"do":"type","text":"CODEX_THERE"},{"do":"wait","s":3}]' >"$lab/steps.json"
  python3 -I "$harness/record.py" --argv "[\"$lab/bin/b/codex\",\"--yolo\",\"resume\",\"$id\"]" --cwd "$home_b/$repo" --script "$lab/steps.json" --out "$lab/b.jsonl" & local one=$!
  python3 -I "$harness/record.py" --argv "[\"$lab/bin/c/codex\",\"--yolo\",\"resume\",\"$id\"]" --cwd "$home_c/$repo" --script "$lab/steps.json" --out "$lab/c.jsonl" & wait $one $!
  picker() { python3 -I -c 'import base64, json, sys
out = b"".join(base64.b64decode(d["b"]) for d in map(json.loads, open(sys.argv[1])) if d["k"] == "o")
print("yes" if b"Working directory" in out else "no")' "$1"; }
  result "codex asks which folder when the rollout's cwd is the other machine's" "$(picker "$lab/c.jsonl")" yes
  result "codex asks nothing once cwd is rewritten" "$(picker "$lab/b.jsonl")" no
  result "codex carries on from the rollout alone" "$(carried CODEX_THERE CODEX_NOTE)" yes
}

echo "a: $("$claude_a" --version), $("$codex_a" --version 2>/dev/null)"
echo "b: $("$claude_b" --version), $("$codex_b" --version 2>/dev/null)"
(claude_moves; exit $failed) & one=$!
(codex_moves; exit $failed) & two=$!
wait $one; first=$?
wait $two; second=$?
exit $((first || second))
