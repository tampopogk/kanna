scenario task_shelf M4
task_shelf() {
  start_daemon && start_app || { echo "task_shelf line $LINENO"; return 1; }
  local repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/local/repo" agent="$repo_root/tools/mock-agent/mock-agent"
  mkdir -p "$repo" && git -C "$repo" init -q -b main && git -C "$repo" -c user.email=e@e -c user.name=e commit -q --allow-empty -m first || { echo "task_shelf line $LINENO"; return 1; }
  repo="$(cd "$repo" && pwd -P)"
  in_repo() { (cd "$repo" && kanna "$@"); }
  local added; added="$(in_repo task new "Fix it" "hello there" --agent "$agent" 2>&1)"
  [[ "$added" =~ ^"added "(task-[0-9a-f]{4,8})" \"Fix it\" to the Shelf of $repo"$ && "${BASH_REMATCH[1]}" == "$(sid 1)" ]] || { echo "task_shelf line $LINENO: $added"; return 1; }
  in_repo task new "Plain" >/dev/null || { echo "task_shelf line $LINENO"; return 1; }
  [[ "$(cd "$KANNA_STATE_DIR" && kanna task new "Nowhere" 2>&1)" == *"belongs to a git repo"* ]] || { echo "task_shelf line $LINENO"; return 1; }
  in_repo task list | placed | grep -qE '^'"$(sid 1)"' +Fix it +Shelf +stopped$' || { in_repo task list; return 1; }
  expected="took $(sid 2) off the Shelf"; says kanna task done $(tid 2) || { echo "task_shelf line $LINENO"; return 1; }
  stop_app; stop_daemon; start_daemon && start_app || { echo "task_shelf line $LINENO"; return 1; }
  in_repo task list | placed | grep -qE '^'"$(sid 1)"' +Fix it +Shelf' || { echo "the Shelf didn't survive a restart"; in_repo task list; return 1; }
  local started wt; started="$(kanna task pick $(tid 1))" || { echo "task_shelf line $LINENO"; return 1; }
  [[ "$started" =~ ^"moved $(sid 1) to the Desk: term-1 in $repo/.kanna-worktrees/"(task-[0-9a-f]{8})" ("(task-[0-9a-f]{8})")"$ && "${BASH_REMATCH[1]}" == "${BASH_REMATCH[2]}" ]] || { echo "task_shelf line $LINENO: $started"; return 1; }
  wt="$repo/.kanna-worktrees/${BASH_REMATCH[1]}"
  check wait_for 5 eval '[[ "$(pane "Fix it" id)" == term-1 ]]' || { echo "task_shelf line $LINENO"; return 1; }
  check test "$(git -C "$wt" branch --show-current)" == "${wt##*/}" || { echo "task_shelf line $LINENO"; return 1; }
  check test -z "$(git -C "$repo" status --porcelain)" || { echo "task_shelf line $LINENO"; return 1; }
  in_repo task list | placed | grep -qE '^'"$(sid 1)"' +Fix it +Desk' || { in_repo task list; return 1; }
  check wait_for 5 is "Fix it" status idle || { echo "task_shelf line $LINENO"; return 1; }
  KANNA_TERMINAL=term-1 kanna task send planner "done" >/dev/null || { echo "task_shelf line $LINENO"; return 1; }
  in_repo task list | placed | grep -qE '^'"$(sid 1)"' +Fix it +Desk +replied( |$)' || { echo "task_shelf: a message waiting for the planner isn't replied"; in_repo task list; return 1; }
  git -C "$wt" -c user.email=e@e -c user.name=e commit -q --allow-empty -m work || { echo "task_shelf line $LINENO"; return 1; }
  in_repo task list | placed | grep -qE '^'"$(sid 1)"' +Fix it +Desk +replied( |$)' || { echo "task_shelf: an unmerged task reads as merged"; in_repo task list; return 1; }
  git -C "$repo" -c user.email=e@e -c user.name=e merge -q --no-ff -m merged "${wt##*/}" || { echo "task_shelf line $LINENO"; return 1; }
  in_repo task list | placed | grep -qE '^'"$(sid 1)"' +Fix it +Desk +merged( |$)' || { echo "task_shelf: a task merged into main isn't merged"; in_repo task list; return 1; }
  in_repo --json task list | grep -q '"merged":true' || { echo "task_shelf: --json doesn't say merged"; return 1; }
  expected="named $(sid 1) \"Fixed\""; says kanna task name term-1 Fixed || { echo "task_shelf line $LINENO"; return 1; }
  for n in 3 4 5; do in_repo task new "More $n" --agent "$agent" >/dev/null || return 1; done
  kanna task pick $(tid 3) >/dev/null && kanna task pick $(tid 4) >/dev/null || { echo "task_shelf line $LINENO"; return 1; }
  kanna task pick $(tid 5) 2>"$KANNA_STATE_DIR/task_shelf-limit" && { echo "task_shelf line $LINENO"; return 1; }
  grep -q "has 3 tasks on the Desk" "$KANNA_STATE_DIR/task_shelf-limit" || { cat "$KANNA_STATE_DIR/task_shelf-limit"; return 1; }
  in_repo task list | placed | grep -q '^'"$(sid 5)"' .*Shelf' || { echo "task_shelf line $LINENO"; return 1; }
  check test "$(ls "$repo/.kanna-worktrees" | wc -l | tr -d ' ')" == 3 || { echo "task_shelf line $LINENO"; return 1; }
  in_repo open --window new --name plain >/dev/null || { echo "task_shelf line $LINENO"; return 1; }
  in_repo move plain --dock 2>"$KANNA_STATE_DIR/task_shelf-dock" && { echo "task_shelf line $LINENO"; return 1; }
  grep -q "plain isn't a task, and only a task's agent docks" "$KANNA_STATE_DIR/task_shelf-dock" || { cat "$KANNA_STATE_DIR/task_shelf-dock"; return 1; }
  in_repo task list | placed | grep -q ' plain$' && { echo "task_shelf line $LINENO"; return 1; }
  kanna task activate Fixed >/dev/null || { echo "task_shelf line $LINENO"; return 1; }
  check test "$(kanna workspace list --all --json | python3 -c 'import json, sys; print([w["dock"].get("frozen") for w in json.load(sys.stdin)["workspaces"] if w["dock"]["id"] == "term-1"])')" == '[True]' || { kanna workspace list --all; return 1; }
  kanna move Fixed --dock right 2>"$KANNA_STATE_DIR/task_shelf-frozen" && { echo "task_shelf line $LINENO"; return 1; }
  grep -q "frozen: Fixed (term-1) is frozen in its dock and doesn't move" "$KANNA_STATE_DIR/task_shelf-frozen" || { cat "$KANNA_STATE_DIR/task_shelf-frozen"; return 1; }
  kanna move plain --to Fixed 2>"$KANNA_STATE_DIR/task_shelf-swap" && { echo "task_shelf line $LINENO"; return 1; }
  grep -q "Fixed (term-1) is frozen in .*'s dock; nothing drops on it" "$KANNA_STATE_DIR/task_shelf-swap" || { cat "$KANNA_STATE_DIR/task_shelf-swap"; return 1; }
  in_repo task list | placed | grep -qE '^'"$(sid 1)"' +Fixed ' || { in_repo task list; return 1; }
  kanna close plain >/dev/null || { echo "task_shelf line $LINENO"; return 1; }
  kanna task done Fixed >/dev/null || { echo "task_shelf line $LINENO"; return 1; }
  kanna task pick $(tid 5) >/dev/null || { echo "task_shelf line $LINENO"; return 1; }
  check wait_for 10 eval '[[ ! -e "$wt" ]]' || { echo "task_shelf: the done task's worktree, merged and clean, was kept"; return 1; }
}

scenario desk_shelf M4
desk_shelf() {
  local repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/local/repo"
  mkdir -p "$repo" && git -C "$repo" init -q -b main && git -C "$repo" -c user.email=e@e -c user.name=e commit -q --allow-empty -m first || { echo "desk_shelf line $LINENO"; return 1; }
  repo="$(cd "$repo" && pwd -P)"
  mkdir -p "$repo/.kanna" && printf '{"planning": {"context": 400000}}\n' >"$repo/.kanna/config.json"
  rm "$KANNA_AGENTS_HOME/.kanna-v4/agents.json"
  start_daemon || { echo "desk_shelf line $LINENO"; return 1; }
  env -u KANNA_NO_INITIAL_WINDOW "$app" --bg >>"$out/app.log" 2>&1 &
  app_pid=$!
  wait_for 10 app_attached || { echo "the app did not attach"; return 1; }
  desk() { raw "{\"id\":1,\"cmd\":\"debug.desk\",\"args\":{\"window\":\"${2:-d1}\"}}" | field "$1"; }
  local planner; check wait_for 10 eval '[[ "$(desk lead)" == term-* ]]' || { desk lead; kanna workspace list --all; return 1; }
  planner="$(desk lead)"
  check test "$(desk page)" == True || { echo "desk_shelf line $LINENO"; return 1; }
  check test "$(desk strip)" == False || { echo "desk_shelf line $LINENO"; return 1; }
  check wait_for 10 shows "$planner" "Folder, repo or name:" || { echo "desk_shelf: the planning terminal in ~ didn't ask where"; kanna read "$planner"; return 1; }
  ! shows "$planner" "Kanna's skills" || { echo "desk_shelf: the planning terminal asked about Kanna's skills, which is the app's to offer"; kanna read "$planner"; return 1; }
  check wait_for 10 eval '[[ "$(skills_toast title)" == "Install Kanna'"'"'s skills?" ]]' || { echo "desk_shelf: no toast offered Kanna's skills"; raw '{"id":1,"cmd":"debug.toasts"}'; return 1; }
  check test "$(skills_toast link)" == "What it installs" && check test "$(skills_toast actions)" == "Don't Install, Install" || { skills_toast actions; return 1; }
  check test ! -e "$KANNA_AGENTS_HOME/.agents" || { echo "desk_shelf: skills were written before the answer"; return 1; }
  skills_picture skills-offer-setup
  skills_press Install || { echo "desk_shelf line $LINENO"; return 1; }
  check wait_for 10 test -f "$KANNA_AGENTS_HOME/.agents/skills/kanna-tasks/SKILL.md" || { echo "desk_shelf: Install didn't install the skills"; return 1; }
  check wait_for 5 eval '[[ "$(skills_toast title)" == "Installed Kanna'"'"'s skills" ]]' || { raw '{"id":1,"cmd":"debug.toasts"}'; return 1; }
  check grep -q "$KANNA_SOCKET" "$KANNA_AGENTS_HOME/.claude/settings.json" || return 1
  ! grep -q SessionStart "$KANNA_AGENTS_HOME/.claude/settings.json" || { echo "desk_shelf: setup installed a SessionStart hook"; return 1; }
  check test "$(cd "$(pane "$planner" cwd)" && pwd -P)" == "$(cd ~ && pwd -P)" || { echo "desk_shelf: Kanna started from no folder should plan in ~"; return 1; }
  check test "$(kanna task list --all | grep -c "$planner")" == 0 || { echo "desk_shelf: the planning terminal is listed as a task"; kanna task list; return 1; }
  kanna send "$planner" "$repo" >/dev/null || { echo "desk_shelf line $LINENO"; return 1; }
  check wait_for 10 eval '[[ "$(desk header)" == "Planning · "*"${repo#/private} · main" ]]' || { desk header; return 1; }
  check wait_for 5 shows "$planner" "No agent Kanna knows is installed" || { kanna read "$planner"; return 1; }
  kanna send "$planner" 'echo "planner=${KANNA_PLANNER-none} context=$CLAUDE_CODE_AUTO_COMPACT_WINDOW"' >/dev/null || { echo "desk_shelf line $LINENO"; return 1; }
  check wait_for 5 shows "$planner" "planner=none context=300000" || { kanna read "$planner"; return 1; }
  (cd "$repo" && KANNA_TERMINAL="$planner" kanna task new "First" "hello" && KANNA_TERMINAL="$planner" kanna task new "Second") >/dev/null || { echo "desk_shelf line $LINENO"; return 1; }
  check wait_for 5 eval '[[ "$(desk shelf)" == "[\"$(tid 1)\", \"$(tid 2)\"]" && "$(desk page)" == True ]]' || { desk shelf; return 1; }
  sleep 0.5; snap d1 desk_shelf-planner >/dev/null
  raw '{"id":1,"cmd":"debug.click","args":{"shelf":"'"$(tid 1)"'","window":"d1"}}' >/dev/null
  check wait_for 10 eval '[[ "$(desk shelf)" == "[\"$(tid 2)\"]" && "$(desk tasks.0.title)" == First ]]' || { desk tasks; return 1; }
  check test "$(desk running)" == 1 || { echo "desk_shelf: the planning terminal counts as a running task"; desk running; return 1; }
  check wait_for 5 shows First "mock-agent" || { echo "desk_shelf line $LINENO"; return 1; }
  raw '{"id":1,"cmd":"debug.click","args":{"task":"'"$(pane First id)"'","window":"d1"}}' >/dev/null
  check wait_for 5 eval '[[ "$(desk window.dock.pane)" == "$(pane First id)" && "$(desk lead)" == None && "$(desk page)" == False && "$(desk strip)" == True ]]' || { raw '{"id":1,"cmd":"debug.desk","args":{"window":"d1"}}'; return 1; }
  check test "$(desk waiting)" == "1 on the Shelf" || { desk waiting; return 1; }
  is "$planner" state running || { echo "desk_shelf: the hidden planning terminal stopped"; return 1; }
  kanna task park First >/dev/null || { echo "desk_shelf line $LINENO"; return 1; }
  check wait_for 5 eval '[[ "$(desk lead)" == "$planner" && "$(desk page)" == True && "$(desk strip)" == False ]]' || { raw '{"id":1,"cmd":"debug.desk","args":{"window":"d1"}}'; return 1; }
  check shows "$planner" "planner=none context=300000" || { echo "desk_shelf: the planning terminal lost its scrollback"; return 1; }
  [[ "$(desk header)" == "Planning · "*"${repo#/private} · main" ]] || { desk header; return 1; }
  kanna task pick $(tid 2) >/dev/null || { echo "desk_shelf line $LINENO"; return 1; }
  (cd "$repo" && kanna task new "Third" && kanna task new "Fourth") >/dev/null || { echo "desk_shelf line $LINENO"; return 1; }
  check wait_for 5 eval '[[ "$(desk running)" == 2 && "$(desk shelf)" == "[\"$(tid 3)\", \"$(tid 4)\"]" ]]' || { desk running; desk shelf; return 1; }
  strip() { desk stripLayout | python3 -c 'import json, sys; print(" ".join(i["task"] + ":" + str(i["key"]) for i in json.load(sys.stdin)["items"]))'; }
  docked() { [[ "$(desk window.dock.pane)" == "$1" ]]; }
  key cmd+2
  check wait_for 5 docked "$(pane Second id)" || { echo "desk_shelf: with two tasks ⌘2 didn't switch to the other one"; return 1; }
  check wait_for 5 eval '[[ "$(strip)" == "$(pane First id):⌘1" ]]' || { echo "desk_shelf: with two tasks the other shows ⌘1"; strip; return 1; }
  key cmd+2
  check wait_for 5 docked "$(pane First id)" || { echo "desk_shelf: with two tasks ⌘2 twice didn't go back"; return 1; }
  key cmd+.
  check wait_for 5 eval '[[ "$(desk page)" == True ]]' || { echo "desk_shelf line $LINENO"; return 1; }
  key cmd+t; key cmd+d
  check test "$(desk window.tabs)" == "[]" || { echo "desk_shelf: the Shelf got a tab"; desk window.tabs; return 1; }
  raw '{"id":1,"cmd":"debug.click","args":{"shelf":"'"$(tid 3)"'","window":"d1"}}' >/dev/null
  check wait_for 10 eval '[[ "$(desk running)" == 3 && "$(desk shelf)" == "[\"$(tid 4)\"]" ]]' || { desk running; desk shelf; return 1; }
  check test "$(desk window.dock)" == None || { echo "desk_shelf: starting a Shelf task docked it"; return 1; }
  local first second third; first="$(pane First id)"; second="$(pane Second id)"; third="$(pane Third id)"
  rows() { desk rows | python3 -c 'import json, sys
print(" ".join(r["task"] + (":active" if r["active"] else "") + (":lit" if r["highlit"] else "") + (":" + r["go"] if r["goShown"] else "") for r in json.load(sys.stdin)))'; }
  check wait_for 5 eval '[[ "$(rows)" == "$first:active:lit $second $third" ]]' || { echo "desk_shelf: the Desk view lists its tasks oldest first, the active one in its place, with no hint until hovered"; rows; return 1; }
  key cmd+1
  check wait_for 5 docked "$third" || { echo "desk_shelf: ⌘1 isn't the task that came to the Desk last"; return 1; }
  check wait_for 5 eval '[[ "$(strip)" == "$first:⌘1 $second:⌘2" ]]' || { echo "desk_shelf: the strip lists the others in key order, ⌘1 first"; strip; return 1; }
  key cmd+1
  check wait_for 5 docked "$first" || { echo "desk_shelf: ⌘1 twice didn't go back to the first task"; return 1; }
  check wait_for 5 eval '[[ "$(strip)" == "$third:⌘1 $second:⌘2" ]]' || { echo "desk_shelf: the strip doesn't reorder by recency when you switch tasks"; strip; return 1; }
  key cmd+2
  check wait_for 5 docked "$second" || { echo "desk_shelf: ⌘2 (1)"; return 1; }
  key cmd+2
  check wait_for 5 docked "$third" || { echo "desk_shelf: ⌘2 (2)"; return 1; }
  key cmd+2
  check wait_for 5 docked "$first" || { echo "desk_shelf: with three tasks ⌘2 three times didn't visit every task"; return 1; }
  key cmd+3; sleep 0.5
  check docked "$first" || { echo "desk_shelf: ⌘3 made a task active"; return 1; }
  key cmd+.
  check wait_for 5 eval '[[ "$(desk page)" == True && "$(rows)" == "$first:active:lit $second $third" ]]' || { echo "desk_shelf: the active task moved in the Desk view"; rows; return 1; }
  raw '{"id":1,"cmd":"debug.click","args":{"shelf":"'"$(tid 4)"'","window":"d1"}}' >/dev/null
  check wait_for 5 eval '[[ "$(desk note)" == "The Desk is full: move a task to the Shelf first (drag it, or ⇧⌘⌫ on its row)." ]]' || { desk note; return 1; }
  stop_app; start_app || { echo "desk_shelf line $LINENO"; return 1; }
  check wait_for 10 eval '[[ "$(desk lead)" == "$planner" ]]' || { echo "desk_shelf: the planning terminal didn't survive the app's restart"; kanna workspace list --all; return 1; }
  check test -z "$(desk note)" || { echo "desk_shelf: the note outlived the app's restart"; desk note; return 1; }
  local toast; toast="$(kanna toast "A fourth waits" --task "$(tid 4)")"; toast="${toast#raised }"
  check wait_for 5 eval 'raw "{\"id\":1,\"cmd\":\"debug.toasts\"}" | grep -qF "\"$toast\""' || { echo "desk_shelf: no toast for the Shelf task: $toast"; return 1; }
  raw '{"id":1,"cmd":"debug.toasts","args":{"click":"'"$toast"'"}}' >/dev/null
  check wait_for 5 eval '[[ "$(desk note)" == "The Desk is full: move a task to the Shelf first (drag it, or ⇧⌘⌫ on its row)." ]]' || { echo "desk_shelf: a Shelf task's toast on a full Desk doesn't note it in the app's words"; desk note; return 1; }
  check test "$(desk page),$(desk noteShown)" == True,True || { echo "desk_shelf: the note isn't in sight: $(desk page),$(desk noteShown)"; return 1; }
  (cd "$repo" && for n in 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20; do kanna task new "Later $n" >/dev/null || exit 1; done) || { echo "desk_shelf line $LINENO"; return 1; }
  check wait_for 5 eval '[[ "$(desk shelf)" == *"$(tid 20)"* ]]' || { echo "desk_shelf line $LINENO"; return 1; }
  check eval '(( $(printf %.0f "$(desk scroll.height)") > $(printf %.0f "$(desk scroll.visible)") ))' || { echo "desk_shelf: 17 Shelf tasks fit the view, so this doesn't check a long Shelf"; return 1; }
  check test "$(desk note),$(desk noteShown)" == "The Desk is full: move a task to the Shelf first (drag it, or ⇧⌘⌫ on its row).,True" || { echo "desk_shelf: a long Shelf pushed the note out of sight: $(desk note),$(desk noteShown)"; return 1; }
  raw '{"id":1,"cmd":"debug.snapshot","args":{"path":"desk_shelf-note.png"}}' >/dev/null && cp "$KANNA_STATE_DIR/desk_shelf-note.png" "$out/desk_shelf-note.png"
  raw '{"id":1,"cmd":"debug.click","args":{"deskNote":"d1"}}' >/dev/null
  check wait_for 5 eval '[[ "$(desk note),$(desk noteShown)" == ",False" ]]' || { echo "desk_shelf: the note's × didn't dismiss it: $(desk note),$(desk noteShown)"; return 1; }
  local refused; refused="$(raw "{\"id\":1,\"cmd\":\"tasks\",\"args\":{\"action\":\"blank\",\"repo\":\"$repo\"}}")"
  [[ "$refused" == *'"ok":false'* && "$refused" == *"tasks needs an action"* ]] || { echo "desk_shelf: the Shelf still starts blank tasks: $refused"; return 1; }
  key cmd+shift+w
  check wait_for 5 eval '! kanna workspace list --all --json | grep -q "\"$planner\""' || { echo "desk_shelf: closing the window left its planning terminal running"; kanna workspace list --all; return 1; }
}

scenario move_to_shelf M4
move_to_shelf() {
  start_daemon && start_app || { echo "move_to_shelf line $LINENO"; return 1; }
  desk() { raw "{\"id\":1,\"cmd\":\"debug.desk\",\"args\":{\"window\":\"${2:-d1}\"}}" | field "$1"; }
  local repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/local/repo" agent="$repo_root/tools/mock-agent/mock-agent"
  mkdir -p "$repo" && git -C "$repo" init -q -b main && git -C "$repo" -c user.email=e@e -c user.name=e commit -q --allow-empty -m first || { echo "move_to_shelf line $LINENO"; return 1; }
  repo="$(cd "$repo" && pwd -P)"
  (cd "$repo" && kanna task new "Later" "hello there" --agent "$agent") >/dev/null || { echo "move_to_shelf line $LINENO"; return 1; }
  local started wt; started="$(kanna task pick $(tid 1))" || { echo "move_to_shelf line $LINENO"; return 1; }
  [[ "$started" =~ " in "([^ ]+)" (" ]] && wt="${BASH_REMATCH[1]/#\~/$HOME}" || { echo "move_to_shelf line $LINENO: $started"; return 1; }
  check wait_for 5 eval '[[ "$(pane Later id)" == term-1 ]]' || { echo "move_to_shelf line $LINENO"; return 1; }
  touch "$wt/work-in-progress"
  (cd "$repo" && kanna task new "Newer" "hello there" --agent "$agent") >/dev/null || { echo "move_to_shelf line $LINENO"; return 1; }
  local pid; pid="$(pane Later pid)"
  expected="moved $(sid 1) to the Shelf, still running: \`kanna task pick $(sid 1)\` brings it back"; says kanna task shelve Later || { echo "move_to_shelf line $LINENO"; return 1; }
  check test "$(ws $(tid 1) where)" == shelf || { echo "move_to_shelf: $(sid 1)'s workspace isn't on the Shelf"; state; return 1; }
  check test "$(pane Later pid)" == "$pid" || { echo "move_to_shelf: the deferred agent stopped"; kanna workspace list --all; return 1; }
  (cd "$repo" && kanna task list) | placed | grep -qE '^'"$(sid 1)"' +Later +Shelf' || { (cd "$repo" && kanna task list); return 1; }
  (cd "$repo" && kanna task list) | placed | grep -qE '^'"$(sid 1)"' .* Desk ' && { echo "move_to_shelf: the deferred task is still on the Shelf"; (cd "$repo" && kanna task list); return 1; }
  check test "$( (cd "$repo" && kanna task list) | grep -oE '^task-[0-9a-f]+' | tr '\n' ' ')" == "$(sid 1) $(sid 2) " || { echo "move_to_shelf: the shelved task isn't listed first, though it's the oldest"; (cd "$repo" && kanna task list); return 1; }
  local opened w; opened="$(cd / && kanna "$repo")" && [[ "$opened" =~ ^(opened|brought\ forward)\ (d[0-9]+) ]] || { echo "move_to_shelf line $LINENO: $opened"; return 1; }
  w="${BASH_REMATCH[2]}"
  check wait_for 5 eval '[[ "$(desk empty "$w")" == True && "$(desk shelf "$w")" == "[\"$(tid 1)\", \"$(tid 2)\"]" ]]' || { echo "move_to_shelf: the empty Desk doesn't list the oldest first"; desk shelf "$w"; return 1; }
  (cd "$repo" && kanna task done $(tid 2)) >/dev/null || { echo "move_to_shelf line $LINENO"; return 1; }
  check test -f "$wt/work-in-progress" || { echo "move_to_shelf line $LINENO"; return 1; }
  started="$(kanna task pick $(tid 1))" || { echo "move_to_shelf line $LINENO"; return 1; }
  [[ "$started" == "moved $(sid 1) to the Desk: term-1 in ${wt/#$HOME/\~} ("* ]] || { echo "move_to_shelf: it didn't come back as it was: $started"; return 1; }
  check test "$(ws $(tid 1) where)" == desk || { echo "move_to_shelf line $LINENO"; return 1; }
  check test "$(pane Later pid)" == "$pid" || { echo "move_to_shelf: the agent was started again"; kanna workspace list --all; return 1; }
  check test "$(ls "$repo/.kanna-worktrees" | wc -l | tr -d ' ')" == 1 || { echo "move_to_shelf line $LINENO"; return 1; }
  kanna open --name mine --window new >/dev/null || { echo "move_to_shelf line $LINENO"; return 1; }
  local refused; refused="$(kanna task shelve mine 2>&1)" && { echo "move_to_shelf: a pane that isn't a task was shelved: $refused"; return 1; }
  [[ "$refused" == *'no task "mine"'* ]] || { echo "move_to_shelf: shelving a pane that isn't a task should say why: $refused"; return 1; }
  [[ "$(kanna task shelve nothing 2>&1)" == *'no task "nothing"'* ]] || { echo "move_to_shelf line $LINENO"; return 1; }
}

scenario drag_to_shelf M4
drag_to_shelf() {
  start_daemon && start_app || return 1
  desk() { raw '{"id":1,"cmd":"debug.desk","args":{"window":"d1"}}' | field "$1"; }
  drag_row() { raw "{\"id\":1,\"cmd\":\"debug.click\",\"args\":{\"task\":\"$1\",\"window\":\"d1\",\"drop\":\"$2\"}}" | grep -q '"ok":true'; sleep 0.5; }
  desk_task first && desk_task second || return 1
  local front back pid
  front="$(pane first id)" back="$(pane second id)" pid="$(pane second pid)"
  kanna task activate first >/dev/null && kanna task park first >/dev/null || return 1
  check wait_for 5 eval '[[ "$(desk page)" == True && "$(desk active)" == "$front" && "$(desk tasks.1.task)" == "$back" ]]' || { echo "drag_to_shelf: the Desk view doesn't show both tasks"; raw '{"id":1,"cmd":"debug.desk","args":{"window":"d1"}}'; return 1; }
  drag_row "$back" desk || { echo "drag_to_shelf: the drag onto the Desk didn't run"; return 1; }
  check test "$(ws $(tid 2) where)" == desk || { echo "drag_to_shelf: a drag dropped on the Desk moved the task"; state; return 1; }
  check test "$(desk active)" == "$front" || { echo "drag_to_shelf: a drag dropped on the Desk made the task active"; return 1; }
  drag_row "$back" shelf || { echo "drag_to_shelf: the drag onto the Shelf didn't run"; return 1; }
  check wait_for 5 eval '[[ "$(ws $(tid 2) where)" == shelf ]]' || { echo "drag_to_shelf: the dragged task isn't on the Shelf"; state; return 1; }
  check test "$(pane second pid)" == "$pid" || { echo "drag_to_shelf: the dragged task's agent stopped"; kanna workspace list --all; return 1; }
  check wait_for 5 eval '[[ "$(desk shelf)" == "[\"$(tid 2)\"]" && "$(desk tasks.0.task)" == "$front" && "$(desk tasks.1)" == "" ]]' || { echo "drag_to_shelf: the Desk view didn't move the row to the Shelf"; raw '{"id":1,"cmd":"debug.desk","args":{"window":"d1"}}'; return 1; }
  check test "$(desk active)" == "$front" || { echo "drag_to_shelf: shelving another task changed the active one"; return 1; }
  check test "$(desk page)" == True || { echo "drag_to_shelf: the Desk view stopped showing"; return 1; }
  drag_row "$front" shelf || { echo "drag_to_shelf: the drag of the active task didn't run"; return 1; }
  check wait_for 5 eval '[[ "$(ws $(tid 1) where)" == shelf && "$(desk active)" == None && "$(desk page)" == True ]]' || { echo "drag_to_shelf: shelving the active task should leave none active, the Desk view showing"; raw '{"id":1,"cmd":"debug.desk","args":{"window":"d1"}}'; return 1; }
}

scenario shelf_row_status M4
shelf_row_status() {
  start_daemon && start_app || { echo "shelf_row_status line $LINENO"; return 1; }
  local repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/local/repo" agent="$repo_root/tools/mock-agent/mock-agent"
  mkdir -p "$repo" && git -C "$repo" init -q -b main && git -C "$repo" -c user.email=e@e -c user.name=e commit -q --allow-empty -m first || { echo "shelf_row_status line $LINENO"; return 1; }
  repo="$(cd "$repo" && pwd -P)"
  in_repo() { (cd "$repo" && kanna "$@"); }
  in_repo task new "Runs" "hello there" --agent "$agent" >/dev/null && in_repo task new "Waits" "hello there" --agent "$agent" --after "$(tid 1)" >/dev/null && in_repo task new "Stays" "hello there" --agent "$agent" >/dev/null || { echo "shelf_row_status line $LINENO"; return 1; }
  local opened w; opened="$(cd / && kanna "$repo")" && [[ "$opened" =~ ^opened\ (d[0-9]+) ]] || { echo "shelf_row_status line $LINENO: $opened"; return 1; }
  w="${BASH_REMATCH[1]}"
  desk() { raw "{\"id\":1,\"cmd\":\"debug.desk\",\"args\":{\"window\":\"$w\"}}" | field "$1"; }
  dot() { local n; for n in 0 1 2; do [[ "$(desk scroll.dots.$n.task)" == "$1" ]] && desk scroll.dots.$n.dot; done; }
  check wait_for 10 eval '[[ "$(dot $(tid 1))" == circle && "$(dot $(tid 2))" == dashed && "$(dot $(tid 3))" == circle ]]' || { echo "shelf_row_status: stopped and blocked rows should show circles"; desk scroll; return 1; }
  kanna task start "$(tid 1)" >/dev/null || { echo "shelf_row_status line $LINENO"; return 1; }
  check wait_for 10 eval '[[ "$(pane Runs id)" == term-* ]]' || { echo "shelf_row_status line $LINENO"; return 1; }
  check wait_for 10 eval '[[ "$(dot $(tid 1))" == idle || "$(dot $(tid 1))" == working ]]' || { echo "shelf_row_status: a running Shelf task has no dot"; desk scroll; return 1; }
  check wait_for 10 is Runs status idle || { echo "shelf_row_status line $LINENO"; return 1; }
  check wait_for 5 eval '[[ "$(dot $(tid 1))" == idle ]]' || { echo "shelf_row_status: an idle Shelf task's dot isn't idle"; desk scroll; return 1; }
  kanna send Runs turn >/dev/null || { echo "shelf_row_status line $LINENO"; return 1; }
  check wait_for 5 eval '[[ "$(dot $(tid 1))" == working ]]' || { echo "shelf_row_status: a working Shelf task's dot isn't working"; desk scroll; return 1; }
  check wait_for 10 eval '[[ "$(dot $(tid 1))" == needs-you ]]' || { echo "shelf_row_status: the Shelf task's dot doesn't show it needs you"; desk scroll; return 1; }
  sleep 0.5; snap "$w" shelf_row_status-needs >/dev/null
  check test "$(dot $(tid 2))" == dashed || { echo "shelf_row_status: the blocked row changed"; desk scroll; return 1; }
  check test "$(dot $(tid 3))" == circle || { echo "shelf_row_status: the stopped row changed"; desk scroll; return 1; }
  kanna task stop "$(tid 1)" >/dev/null || { echo "shelf_row_status line $LINENO"; return 1; }
  check wait_for 10 eval '[[ "$(in_repo task list | placed | grep -cE "Runs +Shelf +stopped")" == 1 ]]' || { echo "shelf_row_status: the task didn't stop"; in_repo task list; return 1; }
  sleep 0.5
  check test "$(dot $(tid 1))" == needs-you || { echo "shelf_row_status: a task stopped while it needed you lost its dot"; desk scroll; return 1; }
  stop_app; start_app || { echo "shelf_row_status line $LINENO"; return 1; }
  check wait_for 10 eval '[[ "$(dot $(tid 1))" == needs-you ]]' || { echo "shelf_row_status: the dot didn't survive restarting the app"; desk scroll; return 1; }
  kanna task start "$(tid 1)" >/dev/null || { echo "shelf_row_status line $LINENO"; return 1; }
  check wait_for 10 is Runs status idle || { echo "shelf_row_status line $LINENO"; return 1; }
  check wait_for 5 eval '[[ "$(dot $(tid 1))" == idle ]]' || { echo "shelf_row_status: a restarted task doesn't show its status"; desk scroll; return 1; }
  kanna task stop "$(tid 1)" >/dev/null || { echo "shelf_row_status line $LINENO"; return 1; }
  check wait_for 10 eval '[[ "$(in_repo task list | placed | grep -cE "Runs +Shelf +stopped")" == 1 ]]' || { echo "shelf_row_status: the task didn't stop"; in_repo task list; return 1; }
  sleep 0.5
  check test "$(dot $(tid 1))" == idle || { echo "shelf_row_status: a task stopped while idle lost its dot"; desk scroll; return 1; }
}

scenario shelf_and_back M4
shelf_and_back() {
  start_daemon && start_app || { echo "shelf_and_back line $LINENO"; return 1; }
  local repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/local/repo" agent="$repo_root/tools/mock-agent/mock-agent"
  mkdir -p "$repo" && git -C "$repo" init -q -b main && git -C "$repo" -c user.email=e@e -c user.name=e commit -q --allow-empty -m first || { echo "shelf_and_back line $LINENO"; return 1; }
  repo="$(cd "$repo" && pwd -P)"
  local w
  desk() { raw "{\"id\":1,\"cmd\":\"debug.desk\",\"args\":{\"window\":\"$w\"}}" | field "$1"; }
  (cd "$repo" && kanna task new "Later" "hello there" --agent "$agent") >/dev/null || { echo "shelf_and_back line $LINENO"; return 1; }
  kanna task pick $(tid 1) >/dev/null || { echo "shelf_and_back line $LINENO"; return 1; }
  check wait_for 5 eval '[[ "$(pane Later id)" == term-* ]]' || { echo "shelf_and_back line $LINENO"; return 1; }
  local pulled; pulled="$(kanna task activate Later)" && [[ "$pulled" =~ " active on "(d[0-9]+)$ ]] || { echo "shelf_and_back line $LINENO: $pulled"; return 1; }
  w="${BASH_REMATCH[1]}"
  check wait_for 10 eval '[[ "$(desk window.dock.pane)" == "$(pane Later id)" ]]' || { raw '{"id":1,"cmd":"debug.desk","args":{"window":"'"$w"'"}}'; return 1; }
  check test "$(ws $(tid 1) where)" == desk || { echo "shelf_and_back: $(sid 1)'s workspace isn't on the app's Shelf"; state; return 1; }
  check wait_for 5 shows Later "mock-agent" || { echo "shelf_and_back line $LINENO"; return 1; }
  local task pid; task="$(pane Later id)" pid="$(pane Later pid)"
  KANNA_TERMINAL="$task" kanna open --name side --cmd 'echo SIDE-READY; exec cat' >/dev/null || { echo "shelf_and_back line $LINENO"; return 1; }
  check wait_for 5 eval '[[ "$(dwin "$w" tabs)" == *"$(pane side id)"* ]]' || { echo "shelf_and_back: the side terminal isn't on the task's Desk"; kanna workspace list --all --json; return 1; }
  local tabs; tabs="$(dwin "$w" tabs)"
  raw '{"id":1,"cmd":"debug.menu","args":{"item":"Move to Shelf"}}' | grep -q '"ok":true' || { echo "shelf_and_back: Move to Backlog didn't run"; return 1; }
  check wait_for 5 eval '[[ "$(desk empty)" == True && "$(desk shelf)" == "[\"$(tid 1)\"]" && "$(desk tasks)" == "[]" && "$(desk running)" == 0 ]]' || { raw '{"id":1,"cmd":"debug.desk","args":{"window":"'"$w"'"}}'; return 1; }
  check test "$(desk window.dock)" == None || { echo "shelf_and_back: the task is still on the Desk"; return 1; }
  check test "$(ws $(tid 1) where)" == shelf || { echo "shelf_and_back line $LINENO"; return 1; }
  check test "$(pane Later pid)" == "$pid" || { echo "shelf_and_back: Move to Backlog stopped the agent"; return 1; }
  kanna send Later "work 1" >/dev/null || { echo "shelf_and_back line $LINENO"; return 1; }
  check wait_for 10 shows Later "WORK_DONE" || { echo "shelf_and_back: the agent didn't keep working on the Shelf"; kanna read Later; return 1; }
  is side state running || { echo "shelf_and_back: the task's tab stopped on the Shelf"; return 1; }
  stop_app; stop_daemon; start_daemon && start_app || { echo "shelf_and_back line $LINENO"; return 1; }
  check wait_for 10 eval '[[ "$(desk shelf)" == "[\"$(tid 1)\"]" && "$(desk tasks)" == "[]" ]]' || { echo "shelf_and_back: the Shelf task didn't survive a restart"; raw '{"id":1,"cmd":"debug.desk","args":{"window":"'"$w"'"}}'; return 1; }
  check test "$(pane Later pid)" == "$pid" || { echo "shelf_and_back: the restart stopped the agent"; return 1; }
  check test "$(ws $(tid 1) where)" == shelf || { echo "shelf_and_back: $(sid 1)'s workspace didn't come back on the Shelf"; state; return 1; }
  raw '{"id":1,"cmd":"debug.click","args":{"shelf":"'"$(tid 1)"'","window":"'"$w"'"}}' >/dev/null
  check wait_for 10 eval '[[ "$(desk shelf)" == "[]" && "$(desk tasks.0.task)" == "$task" ]]' || { raw '{"id":1,"cmd":"debug.desk","args":{"window":"'"$w"'"}}'; return 1; }
  check test "$(pane Later pid)" == "$pid" || { echo "shelf_and_back: Move to Shelf started the agent again"; return 1; }
  kanna task activate Later >/dev/null || { echo "shelf_and_back line $LINENO"; return 1; }
  check wait_for 5 eval '[[ "$(desk window.dock.pane)" == "$task" ]]' || { echo "shelf_and_back line $LINENO"; return 1; }
  check test "$(dwin "$w" tabs)" == "$tabs" || { echo "shelf_and_back: the task's tabs didn't come back as they were"; dwin "$w" tabs; return 1; }
  check shows side "SIDE-READY" || { echo "shelf_and_back: the side terminal lost its screen"; return 1; }
}

scenario shelf_search M4
shelf_search() {
  local agent="$repo_root/tools/mock-agent/mock-agent" repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/local/repo"
  mkdir -p "$repo" && git -C "$repo" init -q -b main && git -C "$repo" -c user.email=e@e -c user.name=e commit -q --allow-empty -m first || { echo "shelf_search line $LINENO"; return 1; }
  repo="$(cd "$repo" && pwd -P)"
  start_daemon || { echo "shelf_search line $LINENO"; return 1; }
  env -u KANNA_NO_INITIAL_WINDOW KANNA_START_DIR="$repo" "$app" --bg >>"$out/app.log" 2>&1 &
  app_pid=$!
  wait_for 10 app_attached || { echo "the app did not attach"; return 1; }
  desk() { raw '{"id":1,"cmd":"debug.desk","args":{"window":"d1"}}' | field "$1"; }
  search() { desk search."$1"; }
  type() { raw "{\"id\":1,\"cmd\":\"debug.type\",\"args\":{\"focused\":true,\"text\":\"$1\"}}" >/dev/null; sleep 0.3; }
  check wait_for 10 eval '[[ "$(desk lead)" == term-* ]]' || { echo "shelf_search: no planning terminal"; kanna workspace list --all; return 1; }
  check test "$(search shown)" == False || { echo "shelf_search: a search field over an empty Shelf"; return 1; }
  (cd "$repo" && kanna task new "Fix flaky status test" "agent_status in the e2e waits for working; follow the status" --agent "$agent" \
    && kanna task new "Resume every agent's session" "Give codex its own session ID and resume it" --agent "$agent" \
    && kanna task new "Shelf strip shows parked time" "Show how long ago each item was parked" --agent "$agent" \
    && kanna task new "Start tasks past the Shelf" "Let a fourth task wait for a slot" --agent "$agent") >/dev/null || { echo "shelf_search line $LINENO"; return 1; }
  for i in $(seq 5 12); do (cd "$repo" && kanna task new "Task $i" "hello" --agent "$agent") >/dev/null || { echo "shelf_search line $LINENO"; return 1; }; done
  check wait_for 5 eval '[[ "$(desk shelf)" == *"$(tid 12)"* && "$(search shown)" == True ]]' || { desk shelf; desk search; return 1; }
  key cmd+f
  check test "$(search focused)" == True || { echo "shelf_search: ⌘F didn't reach the Shelf search"; desk responder; return 1; }
  local at; at="$(search left),$(search right)"
  type shelf
  check test "$(search left),$(search right)" == "$at" || { echo "shelf_search: the search field moved as the count changed"; desk search; return 1; }
  check test "$(search found)" == '["'"$(tid 3)"'", "'"$(tid 4)"'"]' || { desk search; return 1; }
  check test "$(search selected)" == 0 || { desk search; return 1; }
  type " parked"
  check test "$(search found)" == '["'"$(tid 3)"'"]' || { desk search; return 1; }
  key escape
  check test "$(search query)" == "" || { echo "shelf_search: esc didn't clear the search"; desk search; return 1; }
  check test "$(search found | grep -o '"t' | wc -l | tr -d ' ')" == 12 || { desk search; return 1; }
  check test "$(search focused)" == True || { desk search; return 1; }
  key escape
  check test "$(search focused)" == False || { echo "shelf_search: a second esc stayed in the search"; desk search; return 1; }
  check test "$(desk responder)" == TerminalSurfaceView || { echo "shelf_search: a second esc didn't go back to the planning terminal"; desk responder; return 1; }
  key cmd+f; type "RESUME codex"
  check test "$(search found)" == '["'"$(tid 2)"'"]' || { echo "shelf_search: no match on a first message, ignoring case"; desk search; return 1; }
  type " nothing"
  check test "$(search found)" == '[]' || { desk search; return 1; }
  key escape; type "$(sid 12 | tr a-z A-Z)"
  check test "$(search found)" == '["'"$(tid 12)"'"]' || { echo "shelf_search: ⌘F didn't find a task by its ID"; desk search; return 1; }
  type " hello"
  check test "$(search found)" == '["'"$(tid 12)"'"]' || { echo "shelf_search: ⌘F didn't find a task by its ID and a word"; desk search; return 1; }
  key escape; type shelf
  raw '{"id":1,"cmd":"debug.app","args":{"appearance":"light"}}' >/dev/null; sleep 0.3; snap d1 shelf_search-light >/dev/null
  raw '{"id":1,"cmd":"debug.app","args":{"appearance":"dark"}}' >/dev/null; sleep 0.3; snap d1 shelf_search-dark >/dev/null
  key down
  check test "$(search selected)" == 1 || { desk search; return 1; }
  key down
  check test "$(search selected)" == 1 || { echo "shelf_search: the selection ran past the last match"; desk search; return 1; }
  key up
  check test "$(search selected)" == 0 || { desk search; return 1; }
  key down; key return
  check wait_for 10 eval '[[ "$(desk shelf)" != *"$(tid 4)"* && "$(desk tasks.0.title)" == "Start tasks past the Shelf" ]]' || { desk shelf; desk tasks; desk note; return 1; }
  check test "$(search query),$(search found)" == 'shelf,["'"$(tid 3)"'"]' || { echo "shelf_search: the search didn't stay after moving its task to the Desk"; desk search; return 1; }
  local listed; listed="$(cd "$repo" && kanna task list shelf | placed)"
  check test "$(wc -l <<<"$listed" | tr -d ' ')" == 2 || { echo "$listed"; return 1; }
  [[ "$listed" == *"Start tasks past the Shelf"*"Desk"* && "$listed" == *"$(sid 3)"*"Shelf"* ]] || { echo "shelf_search: kanna task list QUERY"; echo "$listed"; return 1; }
  listed="$(cd "$repo" && kanna task list "$(sid 12)")"
  [[ "$(wc -l <<<"$listed" | tr -d ' ')" == 2 && "$listed" == "Shelf"*"$(sid 12)"*"Task 12"* ]] || { echo "shelf_search: kanna task list TASK"; echo "$listed"; return 1; }
  local done; done="$(sid 11)"
  (cd "$repo" && kanna task done "$done") >/dev/null || { echo "shelf_search line $LINENO"; return 1; }
  listed="$(cd "$repo" && kanna task list "$done")"
  [[ "$listed" == "$done \"Task 11\" is done (just now)" ]] || { echo "shelf_search: kanna task list on a done task's ID"; echo "$listed"; return 1; }
}

scenario task_start_stop M4
task_start_stop() {
  local logged; logged="$(cat "$out/daemon.log" 2>/dev/null | wc -l)"
  start_daemon && start_app || { echo "task_start_stop line $LINENO"; return 1; }
  local repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/local/repo" agent="$KANNA_STATE_DIR/bin/claude"
  mkdir -p "$repo" "${agent%/*}" && ln -s "$repo_root/tools/mock-agent/mock-agent" "$agent" || { echo "task_start_stop line $LINENO"; return 1; }
  git -C "$repo" init -q -b main && git -C "$repo" -c user.email=e@e -c user.name=e commit -q --allow-empty -m first || { echo "task_start_stop line $LINENO"; return 1; }
  repo="$(cd "$repo" && pwd -P)"
  local n listed
  for n in 1 2 3 4 5; do (cd "$repo" && kanna task new "Task $n" "hello $n" --agent "$agent") >/dev/null || { echo "task_start_stop line $LINENO"; return 1; }; done
  for n in 1 2 3 4 5; do
    [[ "$(kanna task start "$(tid $n)")" == "started $(sid $n) on the Shelf: term-"* ]] || { echo "task_start_stop: $(sid $n) didn't start on the Shelf"; return 1; }
  done
  check wait_for 10 eval '[[ "$(cd "$repo" && kanna task list | placed | grep -cE "^task-[0-9a-f]{4,8} +Task [1-5] +Shelf +(idle|working|running)")" == 5 ]]' || { (cd "$repo" && kanna task list); return 1; }
  for n in 1 2 3 4 5; do check wait_for 5 shows "Task $n" "hello $n" || { echo "task_start_stop: Task $n's agent didn't get its first message"; return 1; }; done
  [[ "$(kanna task start $(tid 1) 2>&1)" == *"$(sid 1) is running"* ]] || { echo "task_start_stop line $LINENO"; return 1; }
  for n in 1 2 3; do kanna task pick "$(tid $n)" >/dev/null || { echo "task_start_stop: $(sid $n) didn't move to the Shelf"; return 1; }; done
  [[ "$(kanna task pick $(tid 4) 2>&1)" == *"has 3 tasks on the Desk"* ]] || { echo "task_start_stop: a fourth task went to the Shelf"; return 1; }
  listed="$(cd "$repo" && kanna task list | placed)"
  [[ "$(grep -cE ' Desk ' <<<"$listed")" == 3 && "$(grep -cE ' Shelf ' <<<"$listed")" == 2 ]] || { echo "$listed"; return 1; }
  local task session; task="$(pane "Task 1" id)"
  session="$(kanna read "Task 1" | tr -d '\r\n' | sed -n 's/.*--session-id *\([0-9a-f-]\{36\}\).*/\1/p')"
  [[ "$session" =~ ^[0-9a-f-]{36}$ ]] || { echo "task_start_stop: Task 1 started without a session"; kanna read "Task 1"; return 1; }
  KANNA_TERMINAL="$task" kanna open --name side --cmd 'exec cat' >/dev/null || { echo "task_start_stop line $LINENO"; return 1; }
  expected="stopped $(sid 1); \`kanna task start $(sid 1)\` starts it again"; says kanna task stop "Task 1" || { echo "task_start_stop line $LINENO"; return 1; }
  check is "Task 1" state exited || { echo "task_start_stop: Task 1's agent is still running"; return 1; }
  unwrapped "Task 1" "claude --model mock-model --dangerously-skip-permissions --resume $session" || { echo "task_start_stop: Task 1's agent didn't say its session as it quit"; kanna read "Task 1"; return 1; }
  ! tail -n +"$((logged + 1))" "$out/daemon.log" | grep -E "claude's box in |claude in [^ ]+ didn't exit" || { echo "task_start_stop: Task 1's agent wasn't quit by /exit"; return 1; }
  ! tail -n +"$((logged + 1))" "$out/daemon.log" | grep -E "in $task (has no quit keys|didn't quit)|quit keys in $task " || { echo "task_start_stop: Task 1's agent was hung up"; return 1; }
  check is side state exited || { echo "task_start_stop: Task 1's terminal tab didn't stay, hung up"; kanna workspace list --all; return 1; }
  (cd "$repo" && kanna task list) | placed | grep -qE "^$(sid 1) +Task 1 +Desk +stopped" || { echo "task_start_stop: Task 1 left the Shelf"; (cd "$repo" && kanna task list); return 1; }
  [[ "$(kanna task stop "Task 1" 2>&1)" == *"is stopped"* ]] || { echo "task_start_stop line $LINENO"; return 1; }
  [[ "$(kanna task pick $(tid 4) 2>&1)" == *"has 3 tasks on the Desk"* ]] || { echo "task_start_stop: a stopped task stopped counting on the Shelf"; return 1; }
  [[ "$(kanna task start "Task 1")" == "started $(sid 1) again: term-"* ]] || { echo "task_start_stop line $LINENO"; return 1; }
  check wait_for 5 eval '[[ "$(kanna read "Task 1" | tr -d "\r\n")" == *"--resume $session"* ]]' || { echo "task_start_stop: Task 1 didn't resume its conversation"; kanna read "Task 1"; return 1; }
  check wait_for 5 is side state running || { echo "task_start_stop: Task 1's terminal tab didn't run again"; kanna workspace list --all; return 1; }
  (cd "$repo" && kanna task list) | placed | grep -qE "^$(sid 1) +Task 1 +Desk +(idle|working|running)" || { (cd "$repo" && kanna task list); return 1; }
  [[ "$(kanna task stop $(tid 5))" == "stopped $(sid 5) on the Shelf; "* ]] || { echo "task_start_stop line $LINENO"; return 1; }
  (cd "$repo" && kanna task list) | placed | grep -qE '^'"$(sid 5)"' +Task 5 +Shelf +stopped' || { (cd "$repo" && kanna task list); return 1; }
  [[ "$(kanna task start $(tid 5))" == "started $(sid 5) again on the Shelf: term-"* ]] || { echo "task_start_stop line $LINENO"; return 1; }
  check wait_for 5 shows "Task 5" "--resume" || { echo "task_start_stop: $(sid 5) didn't resume"; kanna read "Task 5"; return 1; }
  stop_app; stop_daemon; start_daemon && start_app || { echo "task_start_stop line $LINENO"; return 1; }
  KANNA_TERMINAL="$(pane "Task 4" id)" kanna open --name side4 --cmd 'exec cat' >/dev/null || { echo "task_start_stop line $LINENO"; return 1; }
  kanna task stop $(tid 4) >/dev/null || { echo "task_start_stop line $LINENO"; return 1; }
  stop_app; stop_daemon; start_daemon && start_app || { echo "task_start_stop line $LINENO"; return 1; }
  (cd "$repo" && kanna task list) | placed | grep -qE '^'"$(sid 4)"' +Task 4 +Shelf +stopped' || { echo "task_start_stop: a stopped task didn't survive a restart"; (cd "$repo" && kanna task list); return 1; }
  kanna task start $(tid 4) >/dev/null && check wait_for 5 shows "Task 4" "--resume" || { echo "task_start_stop: $(sid 4) didn't resume after a restart"; return 1; }
  check wait_for 5 is side4 state running || { echo "task_start_stop: a hung-up terminal didn't run again after a restart"; kanna workspace list --all; return 1; }
}

scenario task_quit_at_rest M4
task_quit_at_rest() {
  local logged; logged="$(cat "$out/daemon.log" 2>/dev/null | wc -l)"
  start_daemon && start_app || { echo "task_quit_at_rest line $LINENO"; return 1; }
  local repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/local/repo" agent="$KANNA_STATE_DIR/bin/claude"
  mkdir -p "$repo/.kanna" "${agent%/*}" && ln -s "$mock_agent" "$agent" || { echo "task_quit_at_rest line $LINENO"; return 1; }
  git -C "$repo" init -q -b main && git -C "$repo" -c user.email=e@e -c user.name=e commit -q --allow-empty -m first || { echo "task_quit_at_rest line $LINENO"; return 1; }
  repo="$(cd "$repo" && pwd -P)"
  logs() { tail -n +"$((logged + 1))" "$out/daemon.log" | grep -F -- "$1"; }
  status() { raw "{\"id\":1,\"cmd\":\"status\",\"args\":{\"action\":\"explain\",\"pane\":\"$1\"}}" | field status; }
  local id pane
  id="$(cd "$repo" && kanna task new "Ends itself" "say hi" --agent "$agent" | sed -n 's/^added \(task-[0-9a-f]*\).*/\1/p')"
  kanna task start "$id" >/dev/null && check wait_for 10 shows "Ends itself" SAID || { echo "task_quit_at_rest line $LINENO"; return 1; }
  check wait_for 10 eval '[[ "$(status "$(pane "Ends itself" id)")" == idle ]]' || { echo "task_quit_at_rest: the agent didn't report idle"; return 1; }
  kanna send "Ends itself" "run $bin/kanna task done && sleep 1" || { echo "task_quit_at_rest line $LINENO"; return 1; }
  check wait_for 10 eval 'logs "ends its own task, so it quits when its turn ends" >/dev/null' || { echo "task_quit_at_rest: its own Done didn't wait for its turn"; return 1; }
  pane="$(logs "ends its own task" | sed -n 's/.* in \(term-[0-9]*\) ends its own task.*/\1/p' | tail -1)"
  check wait_for 15 eval '[[ "$(cd "$repo" && kanna task list "$id")" == *"is done"* ]]' || { echo "task_quit_at_rest: the task that ran its own Done isn't done"; (cd "$repo" && kanna task list "$id"); return 1; }
  ! logs "$pane isn't at rest" || { echo "task_quit_at_rest: its own Done interrupted it"; return 1; }
  ! logs "in $pane didn't" || { echo "task_quit_at_rest: its own Done didn't quit it by /exit"; return 1; }
  ! logs "box in $pane" || { echo "task_quit_at_rest: its own Done didn't quit it by /exit"; return 1; }
  id="$(cd "$repo" && kanna task new "Works" "say hi" --agent "$agent" | sed -n 's/^added \(task-[0-9a-f]*\).*/\1/p')"
  kanna task start "$id" >/dev/null && check wait_for 10 shows "Works" SAID || { echo "task_quit_at_rest line $LINENO"; return 1; }
  pane="$(pane "Works" id)"
  kanna send "Works" "work 60" && check wait_for 10 eval '[[ "$(status "$pane")" == working ]]' || { echo "task_quit_at_rest: it didn't start working"; return 1; }
  local started=$SECONDS
  [[ "$(kanna task stop "$id")" == "stopped $id on the Shelf; "* ]] || { echo "task_quit_at_rest: the working task didn't stop"; return 1; }
  check is "Works" state exited || { echo "task_quit_at_rest: the working agent is still running"; return 1; }
  (( SECONDS - started < 5 )) || { echo "task_quit_at_rest: stopping the working agent took $((SECONDS - started))s"; return 1; }
  shows "Works" INTERRUPTED && unwrapped "Works" "--resume" || { echo "task_quit_at_rest: Esc didn't bring it to rest before it quit"; kanna read "Works"; return 1; }
  logs "$pane isn't at rest, so it gets esc" >/dev/null && logs "in $pane is at rest, so it's told to exit" >/dev/null || { echo "task_quit_at_rest: the working agent wasn't brought to rest"; return 1; }
  ! logs "in $pane didn't" || { echo "task_quit_at_rest: the working agent got its keys"; return 1; }
  machine_runners 1
  id="$(cd "$repo" && kanna task new "Asks" "turn" --agent "$agent" | sed -n 's/^added \(task-[0-9a-f]*\).*/\1/p')"
  check wait_for 20 eval 'logs "is asking, so it waits with its dialog open" >/dev/null' || { echo "task_quit_at_rest: the runner didn't leave the asking task waiting"; return 1; }
  pane="$(pane "Asks" id)"
  check is "Asks" state running || { echo "task_quit_at_rest: the runner stopped the asking agent"; return 1; }
  [[ "$(kanna task stop "$id")" == "stopped $id on the Shelf; "* ]] || { echo "task_quit_at_rest: the asking task didn't stop"; return 1; }
  check is "Asks" state exited || { echo "task_quit_at_rest: the asking agent is still running"; return 1; }
  logs "in $pane is asking, and any key would answer it, so it's hung up" >/dev/null || { echo "task_quit_at_rest: the asking agent wasn't hung up"; return 1; }
  ! shows "Asks" "Declined." || { echo "task_quit_at_rest: the stop answered its question"; kanna read "Asks"; return 1; }
  ! logs "$pane isn't at rest, so it gets esc" || { echo "task_quit_at_rest: the asking agent got esc"; return 1; }
  [[ "$(cd "$repo" && kanna task list "$id")" == *"needs you"* ]] || { echo "task_quit_at_rest: the asking task wasn't stopped as needs you: $(cd "$repo" && kanna task list "$id")"; return 1; }
}

scenario pick_at_once M4
pick_at_once() {
  local repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/local/repo" agent="$KANNA_STATE_DIR/bin/claude" task seen took card
  mkdir -p "$repo" "${agent%/*}" && ln -s "$mock_agent" "$agent" || { echo "pick_at_once line $LINENO"; return 1; }
  git -C "$repo" init -q -b main && git -C "$repo" -c user.email=e@e -c user.name=e commit -q --allow-empty -m first || { echo "pick_at_once line $LINENO"; return 1; }
  repo="$(cd "$repo" && pwd -P)"
  start_daemon || { echo "pick_at_once line $LINENO"; return 1; }
  env -u KANNA_NO_INITIAL_WINDOW KANNA_START_DIR="$repo" "$app" --bg >>"$out/app.log" 2>&1 &
  app_pid=$!
  wait_for 10 app_attached || { echo "the app did not attach"; return 1; }
  desk() { raw "{\"id\":1,\"cmd\":\"debug.desk\",\"args\":{\"window\":\"d1\"}}" | field "$1"; }
  check wait_for 10 eval '[[ "$(desk lead)" == term-* ]]' || { echo "pick_at_once: no planning terminal"; return 1; }
  (cd "$repo" && kanna task new "Line tables" "hello there" --agent "$agent") >/dev/null && kanna task start $(tid 1) >/dev/null || { echo "pick_at_once line $LINENO"; return 1; }
  check wait_for 5 shows "Line tables" "hello there" || { echo "pick_at_once: the task didn't start"; return 1; }
  task="$(pane "Line tables" id)"
  KANNA_TERMINAL="$task" kanna open --tab --name lines --cmd 'exec cat' >/dev/null && KANNA_TERMINAL="$task" kanna open --tab --name tables --cmd 'exec cat' >/dev/null || { echo "pick_at_once line $LINENO"; return 1; }
  kanna task stop $(tid 1) >/dev/null || { echo "pick_at_once line $LINENO"; return 1; }
  check wait_for 5 is "Line tables" state exited && check is tables state exited || { echo "pick_at_once: the task didn't stop"; return 1; }
  check wait_for 5 eval '[[ "$(desk shelf)" == "[\"$(tid 1)\"]" ]]' || { desk shelf; return 1; }
  seen="$(python3 -c 'import json, socket, sys, time
def ask(cmd, args):
    s = socket.socket(socket.AF_UNIX); s.settimeout(30); s.connect(sys.argv[1])
    s.sendall(json.dumps({"id": 1, "cmd": cmd, "args": args}).encode() + b"\n")
    return json.loads(s.makefile().readline())
start = time.monotonic()
ask("debug.click", {"shelf": sys.argv[2], "window": "d1"})
while time.monotonic() - start < 10:
    d = ask("debug.desk", {"window": "d1"})
    d = d.get("result", d)
    if not d["shelf"] and [t["title"] for t in d["tasks"]] == ["Line tables"]:
        print(round((time.monotonic() - start) * 1000), d["tasks"][0]["task"]); sys.exit(0)
    time.sleep(0.005)
print("never")' "$KANNA_SOCKET" "$(tid 1)")"
  took="${seen%% *}" card="${seen#* }"
  [[ "$took" =~ ^[0-9]+$ ]] || { echo "pick_at_once: the task never reached the Shelf"; desk tasks; desk note; return 1; }
  echo "pick_at_once: on the Shelf ${took}ms after the click"
  (( took <= 200 * stretch )) || { echo "pick_at_once: the task took ${took}ms to reach the Shelf"; return 1; }
  raw '{"id":1,"cmd":"debug.click","args":{"task":"'"$card"'","window":"d1"}}' >/dev/null
  check wait_for 5 eval '[[ "$(desk window.dock.pane)" == "$(pane "Line tables" id)" ]]' || { echo "pick_at_once: pulling it at once didn't put it on the Desk"; raw '{"id":1,"cmd":"debug.desk","args":{"window":"d1"}}'; return 1; }
  check wait_for 5 shows "Line tables" "--resume" || { echo "pick_at_once: its agent didn't come back"; kanna read "Line tables"; return 1; }
  check wait_for 5 is lines state running && check is tables state running || { echo "pick_at_once: its tabs didn't run again"; kanna workspace list --all; return 1; }
  check test "$(desk note)" == "" || { echo "pick_at_once: $(desk note)"; return 1; }
  grep -qE '^[0-9]{4}-[0-9]{2}-[0-9]{2} [0-9:.]{12} kanna-daemon: ' "$out/daemon.log" || { echo "pick_at_once: daemon.log's lines have no time"; tail -3 "$out/daemon.log"; return 1; }
}

scenario pick_keeper_paused M4
pick_keeper_paused() {
  local repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/local/repo" agent="$KANNA_STATE_DIR/bin/claude" keeper task seen took listed
  mkdir -p "$repo" "${agent%/*}" && ln -s "$mock_agent" "$agent" || { echo "pick_keeper_paused line $LINENO"; return 1; }
  git -C "$repo" init -q -b main && git -C "$repo" -c user.email=e@e -c user.name=e commit -q --allow-empty -m first || { echo "pick_keeper_paused line $LINENO"; return 1; }
  repo="$(cd "$repo" && pwd -P)"
  start_daemon || { echo "pick_keeper_paused line $LINENO"; return 1; }
  env -u KANNA_NO_INITIAL_WINDOW KANNA_START_DIR="$repo" "$app" --bg >>"$out/app.log" 2>&1 &
  app_pid=$!
  wait_for 10 app_attached || { echo "the app did not attach"; return 1; }
  desk() { raw "{\"id\":1,\"cmd\":\"debug.desk\",\"args\":{\"window\":\"d1\"}}" | field "$1"; }
  check wait_for 10 eval '[[ "$(desk lead)" == term-* ]]' || { echo "pick_keeper_paused: no planning terminal"; return 1; }
  (cd "$repo" && kanna task new "Line tables" "hello there" --agent "$agent") >/dev/null && kanna task start $(tid 1) >/dev/null || { echo "pick_keeper_paused line $LINENO"; return 1; }
  check wait_for 5 shows "Line tables" "hello there" || { echo "pick_keeper_paused: the task didn't start"; return 1; }
  task="$(pane "Line tables" id)"
  KANNA_TERMINAL="$task" kanna open --tab --name lines --cmd 'exec cat' >/dev/null || { echo "pick_keeper_paused line $LINENO"; return 1; }
  kanna task stop $(tid 1) >/dev/null || { echo "pick_keeper_paused line $LINENO"; return 1; }
  check wait_for 5 is "Line tables" state exited && check is lines state exited || { echo "pick_keeper_paused: the task didn't stop"; return 1; }
  check wait_for 5 eval '[[ "$(desk shelf)" == "[\"$(tid 1)\"]" ]]' || { desk shelf; return 1; }
  keeper="$(cat "$KANNA_STATE_DIR/keeper.pid")"
  [[ "$keeper" =~ ^[0-9]+$ ]] && [[ "$(ps -o command= -p "$keeper")" == *"$KANNA_STATE_DIR"* ]] || { echo "pick_keeper_paused: $keeper isn't this run's keeper"; return 1; }
  kill -STOP "$keeper"
  seen="$(python3 -c 'import json, socket, subprocess, sys, time
def ask(cmd, args):
    s = socket.socket(socket.AF_UNIX); s.settimeout(30); s.connect(sys.argv[1])
    s.sendall(json.dumps({"id": 1, "cmd": cmd, "args": args}).encode() + b"\n")
    return json.loads(s.makefile().readline())
start = time.monotonic()
ask("debug.click", {"shelf": sys.argv[2], "window": "d1"})
while time.monotonic() - start < 10:
    d = ask("debug.desk", {"window": "d1"})
    d = d.get("result", d)
    if not d["shelf"] and [t["title"] for t in d["tasks"]] == ["Line tables"]:
        took = round((time.monotonic() - start) * 1000)
        asked = time.monotonic()
        try:
            listed = subprocess.run([sys.argv[3], "task", "list"], cwd=sys.argv[4], capture_output=True, text=True, timeout=2).stdout
        except subprocess.TimeoutExpired:
            listed = "no answer"
        place, row = "", []
        for line in listed.splitlines():
            place = line.split()[0] if line.split()[:1] in (["Desk"], ["Shelf"]) else place
            row += [place + "  " + line] if "Line tables" in line else []
        print(took, round((time.monotonic() - asked) * 1000), *(row or [listed])); sys.exit(0)
    time.sleep(0.005)
print("never")' "$KANNA_SOCKET" "$(tid 1)" "$bin/kanna" "$repo")"
  sleep 0.5
  kill -CONT "$keeper"
  took="${seen%% *}" listed="${seen#* }"
  [[ "$took" =~ ^[0-9]+$ ]] || { echo "pick_keeper_paused: with the keeper paused, the task never reached the Desk"; desk tasks; desk note; return 1; }
  echo "pick_keeper_paused: on the Desk ${took}ms after the click, the keeper paused; task list (ms, row): $listed"
  (( took <= 200 * stretch )) || { echo "pick_keeper_paused: the task took ${took}ms to reach the Desk"; return 1; }
  [[ "$listed" =~ ^([0-9]+)\ Desk\ .*Line\ tables ]] && (( BASH_REMATCH[1] <= 200 * stretch )) || { echo "pick_keeper_paused: task list, asked while the keeper was paused, answered (ms, where) $listed"; return 1; }
  check wait_for 5 shows "Line tables" "--resume" || { echo "pick_keeper_paused: its agent didn't come back once the keeper went on"; kanna read "Line tables"; return 1; }
  check wait_for 5 is lines state running || { echo "pick_keeper_paused: its tab didn't run again"; kanna workspace list --all; return 1; }
  check test "$(desk note)" == "" || { echo "pick_keeper_paused: $(desk note)"; return 1; }
  kill -0 "$(cat "$KANNA_STATE_DIR/daemon.pid")" || { echo "pick_keeper_paused: the daemon stopped"; tail -5 "$out/daemon.log"; return 1; }
}

scenario task_restart_no_conversation M4
task_restart_no_conversation() {
  start_daemon && start_app || { echo "task_restart_no_conversation line $LINENO"; return 1; }
  local repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/local/repo" agent="$KANNA_STATE_DIR/bin/claude" wizard="$KANNA_STATE_DIR/mock-wizard"
  mkdir -p "$repo" "${agent%/*}" && ln -s "$repo_root/tools/mock-agent/mock-agent" "$agent" && touch "$wizard" || { echo "task_restart_no_conversation line $LINENO"; return 1; }
  git -C "$repo" init -q -b main && git -C "$repo" -c user.email=e@e -c user.name=e commit -q --allow-empty -m first || { echo "task_restart_no_conversation line $LINENO"; return 1; }
  (cd "$repo" && kanna task new Wizard "say hi" --agent "$agent") >/dev/null || { echo "task_restart_no_conversation line $LINENO"; return 1; }
  kanna task pick "$(tid 1)" >/dev/null && kanna task activate "$(tid 1)" >/dev/null || { echo "task_restart_no_conversation line $LINENO"; return 1; }
  check wait_for 10 shows Wizard "--session-id" || { kanna read Wizard; return 1; }
  [[ "$(pane Wizard cmd)" == *"--resume"* ]] || { echo "task_restart_no_conversation: the pane's command isn't the resuming one: $(pane Wizard cmd)"; return 1; }
  kanna restart Wizard >/dev/null
  check wait_for 5 shows Wizard "--session-id" || { echo "task_restart_no_conversation: restart didn't start it fresh"; kanna read Wizard; return 1; }
  rm "$wizard"
  kanna task stop Wizard >/dev/null && check wait_for 5 is Wizard state exited || { echo "task_restart_no_conversation: Wizard didn't stop"; return 1; }
  kanna task start Wizard >/dev/null && check wait_for 5 shows Wizard "SAID" || { echo "task_restart_no_conversation: starting it again didn't give the first message"; kanna read Wizard; return 1; }
  kanna read Wizard | grep -q -- "--session-id" || { echo "task_restart_no_conversation: task start didn't start it fresh"; kanna read Wizard; return 1; }
  kanna restart Wizard >/dev/null
  check wait_for 5 shows Wizard "--resume" || { echo "task_restart_no_conversation: with a conversation, restart didn't resume"; kanna read Wizard; return 1; }
  kanna read Wizard | grep -q "already in use" && { echo "task_restart_no_conversation: the session was started twice"; kanna read Wizard; return 1; }
  return 0
}

scenario task_restart_typing M4
task_restart_typing() {
  start_daemon && start_app || { echo "task_restart_typing line $LINENO"; return 1; }
  local repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/local/repo" agent="$KANNA_STATE_DIR/bin/claude"
  mkdir -p "$repo" "${agent%/*}" && ln -s "$repo_root/tools/mock-agent/mock-agent" "$agent" || { echo "task_restart_typing line $LINENO"; return 1; }
  git -C "$repo" init -q -b main && git -C "$repo" -c user.email=e@e -c user.name=e commit -q --allow-empty -m first || { echo "task_restart_typing line $LINENO"; return 1; }
  (cd "$repo" && kanna task new Typed "hello there" --agent "$agent") >/dev/null || { echo "task_restart_typing line $LINENO"; return 1; }
  kanna task pick "$(tid 1)" >/dev/null && kanna task activate "$(tid 1)" >/dev/null || { echo "task_restart_typing line $LINENO"; return 1; }
  check wait_for 10 shows Typed "hello there" || { kanna read Typed; return 1; }
  local responder
  raw "{\"id\":1,\"cmd\":\"debug.type\",\"args\":{\"pane\":\"$(pane Typed id)\",\"text\":\"before\\r\"}}" >/dev/null
  check wait_for 5 shows Typed "echo: before" || { kanna read Typed; return 1; }
  kanna task stop Typed >/dev/null && check wait_for 5 is Typed state exited || { echo "task_restart_typing: Typed didn't stop"; return 1; }
  kanna task start Typed >/dev/null && check wait_for 5 shows Typed "--resume" || { echo "task_restart_typing: Typed didn't start again"; kanna read Typed; return 1; }
  responder="$(raw '{"id":1,"cmd":"debug.type","args":{"focused":true,"text":"after\r"}}' | field responder)"
  [[ "$responder" == TerminalSurfaceView ]] || { echo "task_restart_typing: the keyboard went to $responder, not the agent's terminal"; return 1; }
  check wait_for 5 shows Typed "echo: after" || { echo "task_restart_typing: keys typed after a restart didn't reach the agent"; kanna read Typed; return 1; }
  [[ "$(kanna read Typed | grep -c "echo: after")" == 1 ]] || { echo "task_restart_typing: the keys reached the agent twice"; kanna read Typed; return 1; }
  kanna task stop Typed >/dev/null && check wait_for 5 is Typed state exited || { echo "task_restart_typing: Typed didn't stop again"; return 1; }
  stop_daemon; start_daemon && check wait_for 10 app_attached || { echo "task_restart_typing line $LINENO"; return 1; }
  kanna task start Typed >/dev/null && check wait_for 5 eval '! shows Typed "echo: after" && shows Typed --resume' || { echo "task_restart_typing: Typed didn't start again after a daemon restart"; kanna read Typed; return 1; }
  responder="$(raw '{"id":1,"cmd":"debug.type","args":{"focused":true,"text":"again\r"}}' | field responder)"
  [[ "$responder" == TerminalSurfaceView ]] || { echo "task_restart_typing: after a daemon restart the keyboard went to $responder"; return 1; }
  check wait_for 5 shows Typed "echo: again" || { echo "task_restart_typing: keys typed after a daemon restart didn't reach the agent"; kanna read Typed; return 1; }
}

scenario task_pane_stop_start M4
task_pane_stop_start() {
  start_daemon && start_app || { echo "task_pane_stop_start line $LINENO"; return 1; }
  local repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/local/repo" agent="$KANNA_STATE_DIR/bin/claude" run side mark="$KANNA_STATE_DIR/ran-once"
  mkdir -p "$repo" "${agent%/*}" && ln -s "$repo_root/tools/mock-agent/mock-agent" "$agent" || { echo "task_pane_stop_start line $LINENO"; return 1; }
  git -C "$repo" init -q -b main && git -C "$repo" -c user.email=e@e -c user.name=e commit -q --allow-empty -m first || { echo "task_pane_stop_start line $LINENO"; return 1; }
  (cd "$repo" && kanna task new OnDesk "hello desk" --agent "$agent" && kanna task new OnShelf "hello shelf" --agent "$agent") >/dev/null || { echo "task_pane_stop_start line $LINENO"; return 1; }
  kanna task pick "$(tid 1)" >/dev/null && kanna task activate "$(tid 1)" >/dev/null || { echo "task_pane_stop_start line $LINENO"; return 1; }
  check wait_for 10 shows OnDesk "hello desk" || { kanna read OnDesk; return 1; }
  local desk; desk="$(pane OnDesk id)"
  KANNA_TERMINAL="$desk" kanna open --tab --name side --cmd "if [ -e '$mark' ]; then echo NEW-RUN; else touch '$mark'; printf '\\033[?2004h'; echo OLD-RUN; fi; exec cat" >/dev/null || { echo "task_pane_stop_start line $LINENO"; return 1; }
  check wait_for 5 shows side OLD-RUN || { kanna read side; return 1; }
  kanna focus side >/dev/null
  check wait_for 5 app_text side OLD-RUN || { raw '{"id":1,"cmd":"debug.text","args":{"pane":"side"}}'; return 1; }
  raw '{"id":1,"cmd":"debug.drop","args":{"pane":"side","text":"PASTED-ONE"}}' >/dev/null
  check wait_for 5 eval 'kanna read side | grep -qF "^[[200~PASTED-ONE^[[201~"' || { echo "task_pane_stop_start: the first run should have bracketed paste on"; kanna read side; return 1; }
  side="$(pane side id)"; run="$(pane side terminal)"

  kanna task stop OnDesk >/dev/null && check wait_for 5 is OnDesk state exited && check wait_for 5 is side state exited || { echo "task_pane_stop_start line $LINENO"; return 1; }
  check is OnDesk id "$desk" && check is side id "$side" || return 1
  kanna task start OnDesk >/dev/null && check wait_for 5 shows OnDesk "--resume" && check wait_for 5 shows side NEW-RUN || { echo "task_pane_stop_start line $LINENO"; return 1; }
  check is OnDesk id "$desk" && check is side id "$side" || { kanna workspace list --all --json; return 1; }
  [[ "$(pane side terminal)" != "$run" ]] || { echo "task_pane_stop_start: the new run needs its own terminal"; return 1; }
  [[ "$(pane OnDesk status)" != exited ]] || { echo "task_pane_stop_start: the new run shouldn't show the old one's status"; return 1; }
  check wait_for 5 app_text side NEW-RUN || { raw '{"id":1,"cmd":"debug.text","args":{"pane":"side"}}'; return 1; }
  ! app_text side OLD-RUN || { echo "task_pane_stop_start: the app kept the old run's scrollback"; raw '{"id":1,"cmd":"debug.text","args":{"pane":"side"}}'; return 1; }
  raw '{"id":1,"cmd":"debug.drop","args":{"pane":"side","text":"PASTED-TWO"}}' >/dev/null
  check wait_for 5 shows side PASTED-TWO || { kanna read side; return 1; }
  ! kanna read side | grep -qF "^[[200~PASTED-TWO" || { echo "task_pane_stop_start: a mode the old run left on came back"; kanna read side; return 1; }

  kanna task start "$(tid 2)" >/dev/null || { echo "task_pane_stop_start line $LINENO"; return 1; }
  check wait_for 10 shows OnShelf "hello shelf" || { kanna read OnShelf; return 1; }
  local shelf; shelf="$(pane OnShelf id)"
  run="$(pane OnShelf terminal)"
  kanna task stop "$(tid 2)" >/dev/null && check wait_for 5 is OnShelf state exited || { echo "task_pane_stop_start line $LINENO"; return 1; }
  check is OnShelf id "$shelf" || return 1
  [[ "$(kanna task start "$(tid 2)")" == *"again on the Shelf: $shelf"* ]] || { echo "task_pane_stop_start: the start should name the same pane"; return 1; }
  check wait_for 5 shows "$shelf" "--resume" || { kanna read "$shelf"; return 1; }
  check is OnShelf id "$shelf" || return 1
  [[ "$(pane OnShelf terminal)" != "$run" ]] || { echo "task_pane_stop_start: the new run needs its own terminal"; return 1; }
  ! shows "$shelf" "hello shelf" || { echo "task_pane_stop_start: the old run's screen came back"; kanna read "$shelf"; return 1; }
  kanna task pick "$(tid 2)" >/dev/null || { echo "task_pane_stop_start line $LINENO"; return 1; }
  check is OnShelf id "$shelf" || return 1
  kanna task shelve "$(tid 2)" >/dev/null || { echo "task_pane_stop_start line $LINENO"; return 1; }
  check is OnShelf id "$shelf" || return 1
}

scenario task_history M4
task_history() {
  local repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/local/repo" agent="$KANNA_STATE_DIR/bin/claude" state="$KANNA_STATE_DIR"
  mkdir -p "$repo" "${agent%/*}" && ln -s "$repo_root/tools/mock-agent/mock-agent" "$agent" || { echo "task_history line $LINENO"; return 1; }
  git -C "$repo" init -q -b main && git -C "$repo" -c user.email=e@e -c user.name=e commit -q --allow-empty -m first || { echo "task_history line $LINENO"; return 1; }
  repo="$(cd "$repo" && pwd -P)"
  printf '{"counter": 3, "tasks": [{"id": "t3", "name": "From JSON", "message": "hi", "repo": "%s", "madeAt": 1700000000, "agent": "%s"}], "running": []}' "$repo" "$agent" >"$state/backlog.json"
  start_daemon && start_app || { echo "task_history line $LINENO"; return 1; }
  [[ -f "$state/kanna.db" && -f "$state/backlog.json.imported" && ! -e "$state/backlog.json" ]] || { echo "task_history: backlog.json wasn't imported"; ls "$state"; return 1; }
  (cd "$repo" && kanna task list) | placed | grep -qE '^'"$(sid 1)"' +From JSON +Shelf' || { echo "task_history: the imported task isn't on the Shelf"; (cd "$repo" && kanna task list); return 1; }
  events() { raw "{\"id\":1,\"cmd\":\"tasks\",\"args\":{\"action\":\"events\",\"task\":\"$1\"}}" | python3 -c 'import json, sys; print(" ".join(e["what"] + ("@" + e["by"] if e["by"] else "") for e in json.load(sys.stdin)["events"] if e["what"] != "status"))'; }
  [[ "$(events "$(tid 1)")" == "made renumbered@daemon" ]] || { echo "task_history: the imported task's events are $(events "$(tid 1)")"; return 1; }
  (cd "$repo" && kanna task new "Fresh" "hello fresh" --agent "$agent") | grep -qE '^added task-[0-9a-f]{4,8} ' || { echo "task_history: a new task didn't get an ID"; return 1; }
  kanna task pick $(tid 2) >/dev/null || { echo "task_history line $LINENO"; return 1; }
  local task window; task="$(pane Fresh id)"
  window="$(KANNA_TERMINAL="$task" kanna task activate "$task")" && window="${window##* active on }" && [[ "$window" =~ ^d[0-9]+$ ]] || { echo "task_history: pull said $window"; return 1; }
  raw "{\"id\":1,\"cmd\":\"debug.click\",\"args\":{\"deskView\":\"$window\"}}" >/dev/null
  check wait_for 5 eval '[[ "$(dwin "$window" dock)" == None ]]' || { echo "task_history: the app's park didn't park"; return 1; }
  kanna task stop "$task" >/dev/null && kanna task start "$task" >/dev/null || { echo "task_history line $LINENO"; return 1; }
  kanna task name $(tid 2) "Fresher" >/dev/null || { echo "task_history line $LINENO"; return 1; }
  check wait_for 5 eval '[[ "$(events $(tid 2))" == *renamed ]]' || { echo "task_history: the rename wasn't recorded: $(events $(tid 2))"; return 1; }
  kanna task shelve $(tid 2) >/dev/null && kanna task done $(tid 2) >/dev/null || { echo "task_history line $LINENO"; return 1; }
  local want="made@user picked@user activated@$task stopped@user started@user renamed shelved@user done@user"
  [[ "$(events $(tid 2))" == "$want" ]] || { echo "task_history: the task's events are \"$(events $(tid 2))\", not \"$want\""; return 1; }
  [[ "$(sqlite3 -readonly "$state/kanna.db" "select place from tasks where id = '$(tid 2)'")" == done ]] || { echo "task_history: a done task's row is gone or not done"; return 1; }
  stop_app; stop_daemon
  local lines; lines="$(wc -l <"$out/daemon.log")"
  rm -f "$state/kanna.db-wal" "$state/kanna.db-shm"
  printf 'this is not a database %.0s' {1..200} >"$state/kanna.db"
  start_daemon && start_app || { echo "task_history line $LINENO"; return 1; }
  tail -n +"$((lines + 1))" "$out/daemon.log" | grep -q "kanna.db can't be used" || { echo "task_history: the daemon didn't say the db was bad"; return 1; }
  tail -n +"$((lines + 1))" "$out/daemon.log" | grep -q "restored .*kanna.db from" || { echo "task_history: the daemon didn't say it restored the db"; return 1; }
  (cd "$repo" && kanna task list) | placed | grep -qE '^'"$(sid 1)"' +From JSON +Shelf' || { echo "task_history: a Shelf task was lost with the db"; (cd "$repo" && kanna task list); return 1; }
  ls "$state" | grep -q '^kanna.db.bad-' || { echo "task_history: the bad db wasn't kept"; return 1; }
}

scenario task_events M4
task_events() {
  local repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/local/repo" fake="$KANNA_STATE_DIR/agents"
  mkdir -p "$repo/.kanna" "$fake" && git -C "$repo" init -q -b main && git -C "$repo" config user.email e@e && git -C "$repo" config user.name e || { echo "task_events line $LINENO"; return 1; }
  ln -s "$repo_root/tools/mock-agent/mock-agent" "$fake/codex"
  repo="$(cd "$repo" && pwd -P)"
  printf '/.kanna\n/.kanna-worktrees\n' >"$repo/.gitignore" && echo base >"$repo/shared" && echo base >"$repo/calm" && git -C "$repo" add . && git -C "$repo" commit -q -m first || { echo "task_events line $LINENO"; return 1; }
  machine_runners 1
  start_daemon && start_app || { echo "task_events line $LINENO"; return 1; }
  in_repo() { (cd "$repo" && kanna "$@"); }
  task_of() { raw '{"id":1,"cmd":"tasks","args":{"action":"list"}}' | python3 -c 'import json, sys
t = [t for t in json.load(sys.stdin)["shelf"] if t["id"] == sys.argv[1]][0]
print("running" if t.get("running") else "stopped" if t.get("folder") else "waiting", t.get("held") or "-", t.get("folder") or "-")' "$1"; }
  in_repo task new "Busy" "work 12" --agent "$fake/codex" >/dev/null || { echo "task_events line $LINENO"; return 1; }
  local busy term folder said; busy="$(tid 1)"
  check wait_for 10 eval '[[ "$(task_of $busy)" == running* ]]' || { echo "task_events: the task didn't run"; return 1; }
  term="$(task_of $busy | cut -d' ' -f2)" folder="$(task_of $busy | cut -d' ' -f3)"
  check wait_for 10 is "$term" status working || { echo "task_events: the task never showed as working"; return 1; }
  [[ "$(in_repo task events "$busy")" == "hears: main-conflicts, base-merged, base-moved" ]] || { echo "task_events: its events start as $(in_repo task events "$busy")"; return 1; }
  echo ours >"$folder/shared" && git -C "$folder" commit -q -am ours || { echo "task_events line $LINENO"; return 1; }
  local main_saved='sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select value from meta where key like '"'"'main:%'"'"'"'
  check wait_for 10 eval '[[ -n "$('"$main_saved"')" ]]' || { echo "task_events: the daemon never saw main"; return 1; }

  echo theirs >"$repo/calm" && git -C "$repo" commit -q -am "no conflict" || { echo "task_events line $LINENO"; return 1; }
  local first; first="$(git -C "$repo" rev-parse HEAD)"
  check wait_for 10 eval '[[ "$('"$main_saved"')" == *"$first" ]]' || { echo "task_events: the daemon didn't see main move"; return 1; }
  in_repo task messages "$busy" | grep -q conflicts && { echo "task_events: told of a conflict that isn't one"; in_repo task messages "$busy"; return 1; }

  echo theirs >"$repo/shared" && git -C "$repo" commit -q -am conflict || { echo "task_events line $LINENO"; return 1; }
  check wait_for 10 eval 'in_repo task messages "$busy" | grep -q "main conflicts with your branch in shared"' || { echo "task_events: main moving into a conflict left no message"; in_repo task messages "$busy"; return 1; }
  check test "$(git -C "$folder" rev-parse --abbrev-ref HEAD)" != main || return 1
  check test "$(cat "$folder/shared")" == ours || { echo "task_events: the worktree was touched"; return 1; }
  git -C "$repo" commit -q --allow-empty -m again || { echo "task_events line $LINENO"; return 1; }
  sleep 1
  check test "$(in_repo task messages "$busy" | grep -c 'main conflicts')" -eq 1 || { echo "task_events: a second move left a second message"; in_repo task messages "$busy"; return 1; }
  shows "$term" "main conflicts with" && { echo "task_events: the message went in mid-turn"; kanna read "$term"; return 1; }
  check wait_for 30 unwrapped "$term" "peer: [message from kanna] main conflicts with your branch in shared: merge or rebase main, rerun your tests" || { echo "task_events: the message didn't arrive at the turn's end"; kanna read "$term"; in_repo task messages "$busy"; return 1; }
  check wait_for 5 eval 'in_repo task events "$busy" | grep -qE "main-conflicts +delivered +main conflicts with your branch in shared"' || { echo "task_events: events doesn't list what was sent"; in_repo task events "$busy"; return 1; }

  said="$(in_repo task subscribe main-moved "$busy")"
  [[ "$said" == *"hears main-moved" ]] || { echo "task_events: subscribe said $said"; return 1; }
  said="$(in_repo task unsubscribe main-conflicts "$busy")"
  [[ "$said" == *"no longer hears main-conflicts" ]] || { echo "task_events: unsubscribe said $said"; return 1; }
  git -C "$folder" merge -q main >/dev/null 2>&1; echo merged >"$folder/shared" && git -C "$folder" add shared && git -C "$folder" commit -q -m merged || { echo "task_events line $LINENO"; return 1; }
  echo ours2 >"$folder/shared" && git -C "$folder" commit -q -am ours2 || { echo "task_events line $LINENO"; return 1; }
  echo theirs2 >"$repo/shared" && git -C "$repo" commit -q -am "moved again" || { echo "task_events line $LINENO"; return 1; }
  check wait_for 10 eval 'in_repo task messages "$busy" | grep -q "main moved: 1 commit"' || { echo "task_events: a subscribed task didn't hear main move"; in_repo task messages "$busy"; return 1; }
  check test "$(in_repo task messages "$busy" | grep -c 'main conflicts')" -eq 1 || { echo "task_events: told of a conflict after unsubscribing"; in_repo task messages "$busy"; return 1; }
  [[ "$(in_repo task subscribe main-wobbled "$busy" 2>&1)" == *"main-conflicts, main-moved, base-merged, base-moved"* ]] || { echo "task_events: an unknown event wasn't refused with the list"; return 1; }
}

scenario blocked_tasks M4
blocked_tasks() {
  start_daemon && start_app || { echo "blocked_tasks line $LINENO"; return 1; }
  local repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/local/repo" agent="$repo_root/tools/mock-agent/mock-agent"
  mkdir -p "$repo" && git -C "$repo" init -q -b main && git -C "$repo" -c user.email=e@e -c user.name=e commit -q --allow-empty -m first || { echo "blocked_tasks line $LINENO"; return 1; }
  repo="$(cd "$repo" && pwd -P)"
  in_repo() { (cd "$repo" && kanna "$@"); }
  in_repo task new "Screenshot command" "hello there" --agent "$agent" >/dev/null && in_repo task new "Status fix" --agent "$agent" >/dev/null || { echo "blocked_tasks line $LINENO"; return 1; }
  local first added; first="$(tid 1)"; added="$(in_repo task new "Diff viewer" "hello there" --agent "$agent" --after "${first:5:4}" 2>&1)"
  [[ "$added" == "added $(sid 3) \"Diff viewer\" to the Shelf of $repo; it waits for $(sid 1)" ]] || { echo "blocked_tasks line $LINENO: $added"; return 1; }
  added="$(in_repo task new "Release notes" --agent "$agent" --after "$(tid 1),$(tid 2)" 2>&1)"
  [[ "$added" == "added $(sid 4) \"Release notes\" to the Shelf of $repo; it waits for $(sid 1), $(sid 2)" ]] || { echo "blocked_tasks line $LINENO: $added"; return 1; }
  [[ "$(in_repo task new "Nowhere" --after t9 2>&1)" == *'no task "t9"'* ]] || { echo "blocked_tasks: a blocker that isn't a task was taken"; return 1; }
  [[ "$(in_repo task edit $(tid 1) --after $(tid 3) 2>&1)" == *"$(sid 3) waits for $(sid 1): they'd wait for each other"* ]] || { echo "blocked_tasks: a task was let wait for itself"; return 1; }
  in_repo task list | placed | grep -qE '^'"$(sid 3)"' +Diff viewer +Shelf +blocked +waits for "Screenshot command"$' || { in_repo task list; return 1; }
  [[ "$(in_repo task start $(tid 3) 2>&1)" == *''"$(sid 3)"' waits for '"$(sid 1)"' "Screenshot command": it can start once it'"'"'s ready or done'* ]] || { echo "blocked_tasks: a blocked task started"; in_repo task list; return 1; }
  in_repo task pick $(tid 3) >/dev/null 2>&1 && { echo "blocked_tasks: a blocked task moved to the Shelf"; return 1; }
  check test ! -e "$repo/.kanna-worktrees" || { echo "blocked_tasks: a blocked task got a worktree"; ls "$repo/.kanna-worktrees"; return 1; }
  stop_app; stop_daemon; start_daemon && start_app || { echo "blocked_tasks line $LINENO"; return 1; }
  in_repo task list | placed | grep -qE '^'"$(sid 4)"' +Release notes +Shelf +blocked +waits for "Screenshot command", "Status fix"$' || { echo "blocked_tasks: blockers didn't survive a restart"; in_repo task list; return 1; }
  local opened w; opened="$(cd / && kanna "$repo")" && [[ "$opened" =~ ^opened\ (d[0-9]+) ]] || { echo "blocked_tasks line $LINENO: $opened"; return 1; }
  w="${BASH_REMATCH[1]}"
  desk() { raw "{\"id\":1,\"cmd\":\"debug.desk\",\"args\":{\"window\":\"$w\"}}" | field "$1"; }
  check wait_for 10 eval '[[ "$(desk scroll.blocked.0.task)" == $(tid 3) ]]' || { desk scroll; return 1; }
  check test "$(desk scroll.blocked.0.go)" == Blocked || { desk scroll.blocked; return 1; }
  check test "$(desk scroll.blocked.0.waits)" == '["Screenshot command"]' || { desk scroll.blocked; return 1; }
  check test "$(desk scroll.blocked.1.waits)" == '["Screenshot command", "Status fix"]' || { desk scroll.blocked; return 1; }
  sleep 0.5; snap "$w" blocked_tasks-blocked >/dev/null
  raw '{"id":1,"cmd":"debug.click","args":{"shelf":"'"$(tid 3)"'","window":"'"$w"'"}}' >/dev/null
  check wait_for 5 eval '[[ "$(desk note)" == "“Diff viewer” waits for “Screenshot command”: it can move once that'"'"'s done." ]]' || { echo "blocked_tasks: clicking a blocked row didn't say why"; desk note; return 1; }
  check test "$(desk running)" == 0 || { echo "blocked_tasks: clicking a blocked row started it"; return 1; }
  local started pane; started="$(kanna task pick $(tid 1))" && [[ "$started" =~ ^"moved $(sid 1) to the Desk: "(term-[0-9]+) ]] || { echo "blocked_tasks line $LINENO: $started"; return 1; }
  pane="${BASH_REMATCH[1]}"
  check wait_for 5 is "$pane" status idle || { echo "blocked_tasks line $LINENO"; return 1; }
  local done; done="$(kanna task done "$pane")" || { echo "blocked_tasks line $LINENO"; return 1; }
  [[ "$done" == *$'\n'"$(sid 3)"' "Diff viewer" can start now: nothing it waits for is left' && "$done" != *$(sid 4)* ]] || { echo "blocked_tasks: done didn't name what it freed: $done"; return 1; }
  check wait_for 10 eval '[[ "$(desk scroll.blocked.0.task)" == $(tid 4) && "$(desk scroll.blocked.0.waits)" == "[\"Status fix\"]" ]]' || { echo "blocked_tasks: the freed row is still blocked"; desk scroll.blocked; return 1; }
  in_repo task list | placed | grep -qE '^'"$(sid 3)"' +Diff viewer +Shelf +stopped$' || { in_repo task list; return 1; }
  raw '{"id":1,"cmd":"debug.click","args":{"shelf":"'"$(tid 3)"'","window":"'"$w"'"}}' >/dev/null
  check wait_for 10 eval '[[ "$(desk running)" == 1 && "$(desk shelf)" == "[\"$(tid 2)\", \"$(tid 4)\"]" ]]' || { echo "blocked_tasks: the freed task didn't start"; desk shelf; desk note; return 1; }
  expected="$(sid 4) waits for nothing: it can start"; says in_repo task edit $(tid 4) --after none || { echo "blocked_tasks line $LINENO"; return 1; }
  in_repo task start $(tid 4) >/dev/null || { echo "blocked_tasks: a task with its blockers taken off didn't start"; return 1; }
  [[ "$(in_repo task edit $(tid 4) --after $(tid 2) 2>&1)" == *"$(sid 4) has started"* ]] || { echo "blocked_tasks: a started task's blockers changed"; return 1; }
}

scenario stacked_tasks M4
stacked_tasks() {
  start_daemon && start_app || { echo "stacked_tasks line $LINENO"; return 1; }
  local repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/local/repo" agent="$repo_root/tools/mock-agent/mock-agent"
  mkdir -p "$repo/.kanna" && printf '{"version": 1, "merge": {"test": "true"}}\n' >"$repo/.kanna/config.json" && printf '.kanna/tmp/\n' >"$repo/.gitignore" && git -C "$repo" init -q -b main && git -C "$repo" add -A && git -C "$repo" -c user.email=e@e -c user.name=e commit -q -m first || { echo "stacked_tasks line $LINENO"; return 1; }
  git -C "$repo" config user.email e@e && git -C "$repo" config user.name e
  repo="$(cd "$repo" && pwd -P)"
  in_repo() { (cd "$repo" && kanna "$@"); }
  in_repo task new A "hello there" --agent "$agent" >/dev/null || { echo "stacked_tasks line $LINENO"; return 1; }
  in_repo task new B "hello there" --agent "$agent" --after "$(tid 1)" >/dev/null && in_repo task new C "hello there" --agent "$agent" --after "$(tid 2)" >/dev/null || { echo "stacked_tasks line $LINENO"; return 1; }
  local a b c; a="$(tid 1)" b="$(tid 2)" c="$(tid 3)"
  folder() { raw '{"id":1,"cmd":"tasks","args":{"action":"list"}}' | python3 -c 'import json, sys
print(next(t["folder"] for t in json.load(sys.stdin)["shelf"] if t["id"] == sys.argv[1]))' "$1"; }
  of() { in_repo task list --json | python3 -c 'import json, sys
t = next(t for t in json.load(sys.stdin)["shelf"] if t["id"] == sys.argv[1])
names = lambda k: ",".join(x.get("name") or x["id"] for x in t.get(k) or [])
print(t.get("merge") or "-", "stale:" + names("stale"), "bases:" + names("bases"))' "$1"; }
  head() { git -C "$1" rev-parse HEAD; }
  [[ "$(in_repo task ready set "$a" 2>&1)" == *"\`kanna task ready set\` is gone: use \`kanna task ready [TASK]\`"* ]] || { echo "stacked_tasks: ready set didn't say it's gone"; return 1; }
  in_repo task start "$a" >/dev/null || { echo "stacked_tasks: A didn't start"; return 1; }
  [[ "$(in_repo task start "$b" 2>&1)" == *"waits for $(sid 1) \"A\": it can start once it's ready or done"* ]] || { echo "stacked_tasks: B started before A was claimed"; return 1; }
  local fa fb fc said; fa="$(folder "$a")"
  git -C "$fa" commit -q --allow-empty -m a1 || return 1
  said="$(in_repo task ready "$a" 2>&1)"
  [[ "$said" == "$(sid 1) is "*$'\n'"$(sid 2) \"B\" can start now: nothing it waits for is left" ]] || { echo "stacked_tasks: ready said $said"; return 1; }
  check wait_for 10 eval '[[ "$(of "$a")" == "ready stale: bases:" ]]' || { echo "stacked_tasks: A claimed and clean isn't ready"; of "$a"; return 1; }
  in_repo task start "$b" >/dev/null || { echo "stacked_tasks: B didn't start on A's claimed work"; return 1; }
  fb="$(folder "$b")"
  check test "$(head "$fb")" == "$(head "$fa")" || { echo "stacked_tasks: B didn't start from A's branch"; return 1; }
  check test "$(of "$b")" == "after stale: bases:A" || { of "$b"; return 1; }
  git -C "$fb" commit -q --allow-empty -m b1 && in_repo task ready "$b" >/dev/null || { echo "stacked_tasks line $LINENO"; return 1; }
  check test "$(of "$b")" == "after stale: bases:A" || { echo "stacked_tasks: a claimed stacked task isn't merges after"; of "$b"; return 1; }
  in_repo task start "$c" >/dev/null || { echo "stacked_tasks: C didn't start on B's claimed work"; return 1; }
  fc="$(folder "$c")"
  check test "$(head "$fc")" == "$(head "$fb")" || { echo "stacked_tasks: C didn't start from B's branch"; return 1; }
  in_repo task list | placed | grep -E '^'"$(sid 2)"' +B +Shelf ' | grep -v ' ready ' | grep -qE ' merges after "A"$' || { echo "stacked_tasks: B doesn't say it merges after A, or says ready"; in_repo task list; return 1; }
  local opened w; opened="$(cd / && kanna "$repo")" && [[ "$opened" =~ ^opened\ (d[0-9]+) ]] || { echo "stacked_tasks line $LINENO: $opened"; return 1; }
  w="${BASH_REMATCH[1]}"
  desk() { raw "{\"id\":1,\"cmd\":\"debug.desk\",\"args\":{\"window\":\"$w\"}}" | field "$1"; }
  stack() { desk scroll.stacked | python3 -c 'import json, sys
print(next((r["stack"] for r in json.load(sys.stdin) if r["task"] == sys.argv[1]), "-"))' "$1"; }
  check wait_for 10 eval '[[ "$(stack "$b")" == "merges after “A”" ]]' || { echo "stacked_tasks: B's Shelf row doesn't show its stack"; desk scroll.stacked; return 1; }
  check wait_for 10 eval '[[ "$(stack "$a")" == "ready" ]]' || { echo "stacked_tasks: A's row doesn't say ready"; desk scroll.stacked; return 1; }

  git -C "$fa" commit -q --allow-empty -m a2 || return 1
  check wait_for 10 eval '[[ "$(of "$b")" == "stale stale:A bases:A" ]]' || { echo "stacked_tasks: a new commit on A didn't make B stale"; of "$b"; return 1; }
  check test "$(of "$a")" == "- stale: bases:" || { echo "stacked_tasks: A is still ready after its branch moved"; of "$a"; return 1; }
  check test "$(of "$c")" == "after stale: bases:B" || { echo "stacked_tasks: C went stale though B's head is in it"; of "$c"; return 1; }
  in_repo task list | placed | grep -qE '^'"$(sid 2)"' +B +Shelf +stale +behind "A"$' || { in_repo task list; return 1; }
  check wait_for 10 eval '[[ "$(stack "$b")" == "stale · behind “A”" ]]' || { echo "stacked_tasks: B's row doesn't show it's stale"; desk scroll.stacked; return 1; }
  sleep 0.5; snap "$w" stacked_tasks-stale >/dev/null
  in_repo task messages "$b" | grep -q "kanna .*\"A\" moved since this task was built on it" || { echo "stacked_tasks: B wasn't told to catch up"; in_repo task messages "$b"; return 1; }
  [[ "$(in_repo task ready "$b" 2>&1)" == *"\"A\" isn't in this branch yet: merge it first (git merge $(head "$fa"))"* ]] || { echo "stacked_tasks: B was let claim without A's new work"; return 1; }

  git -C "$fb" merge -q --no-edit "$(head "$fa")" || return 1
  check wait_for 10 eval '[[ "$(of "$b")" == "after stale: bases:A" ]]' || { echo "stacked_tasks: merging A didn't clear B's staleness"; of "$b"; return 1; }
  check wait_for 10 eval '[[ "$(of "$c")" == "stale stale:B bases:B" ]]' || { echo "stacked_tasks: B's new head didn't make C stale"; of "$c"; return 1; }
  [[ "$(in_repo task ready "$c" 2>&1)" == *"\"B\" isn't in this branch yet"* ]] || { echo "stacked_tasks: C was let claim without B's new work"; return 1; }
  in_repo task ready "$b" >/dev/null || { echo "stacked_tasks: B couldn't claim again"; return 1; }
  in_repo task messages "$c" | grep -q "kanna .*\"B\" is ready again at a new commit" || { echo "stacked_tasks: C wasn't told B is claimed again"; in_repo task messages "$c"; return 1; }
  git -C "$fc" merge -q --no-edit "$(head "$fb")" && in_repo task ready "$c" >/dev/null || { echo "stacked_tasks: C couldn't catch up"; return 1; }
  check wait_for 10 eval '[[ "$(of "$c")" == "after stale: bases:B" ]]' || { of "$c"; return 1; }
  check wait_for 10 eval '[[ "$(desk scroll.stacked)" != *"waits for"* ]]' || { echo "stacked_tasks: a started task's row says it waits"; desk scroll.stacked; return 1; }

  git -C "$repo" merge -q --no-edit "$(head "$fa")" || return 1
  check wait_for 10 eval '[[ "$(of "$b")" == "ready stale: bases:" ]]' || { echo "stacked_tasks: A in main didn't make B ready"; of "$b"; return 1; }
  in_repo task messages "$b" | grep -q "\"A\"'s work is in main now. Nothing you build on" || { echo "stacked_tasks: B wasn't told A landed"; in_repo task messages "$b"; return 1; }
  in_repo task list | placed | grep -qE '^'"$(sid 2)"' +B +Shelf +ready$' || { echo "stacked_tasks: B doesn't list as ready"; in_repo task list; return 1; }

  echo b >"$fb/f" && git -C "$fb" add f && git -C "$fb" commit -q -m b2 && in_repo task ready "$b" >/dev/null || { echo "stacked_tasks line $LINENO"; return 1; }
  check wait_for 10 eval '[[ "$(of "$b")" == "ready stale: bases:" ]]' || { of "$b"; return 1; }
  local objects; objects="$(git -C "$repo" count-objects | cut -d' ' -f1)"
  echo main >"$repo/f" && git -C "$repo" add f && git -C "$repo" commit -q -m m1 || return 1
  check wait_for 10 eval '[[ "$(of "$b")" == "conflicts stale: bases:" ]]' || { echo "stacked_tasks: main conflicting with B didn't show"; of "$b"; return 1; }
  in_repo task list | placed | grep -qE '^'"$(sid 2)"' +B +Shelf +conflicts$' || { echo "stacked_tasks: B doesn't list as conflicts"; in_repo task list; return 1; }
  check wait_for 10 eval '[[ "$(stack "$b")" == "conflicts" ]]' || { echo "stacked_tasks: B's row doesn't show conflicts"; desk scroll.stacked; return 1; }
  check test "$(git -C "$repo" count-objects | cut -d' ' -f1)" -le "$((objects + 4))" || { echo "stacked_tasks: the conflict check wrote into the repo"; git -C "$repo" count-objects; return 1; }
  [[ "$(in_repo task ready "$b" 2>&1)" == *"conflicts with main in f"* ]] || { echo "stacked_tasks: claiming B didn't name the conflict"; return 1; }
  git -C "$fc" merge -q --no-edit "$(head "$fb")" && in_repo task ready "$c" >/dev/null || { echo "stacked_tasks: C couldn't go on because B conflicts with main"; return 1; }
  check wait_for 10 eval '[[ "$(of "$c")" == "after stale: bases:B" ]]' || { echo "stacked_tasks: C stopped because B conflicts with main"; of "$c"; return 1; }
  raw '{"id":1,"cmd":"tasks","args":{"action":"events","task":"'"$b"'"}}' | python3 -c 'import json, sys
seen = [e["what"] for e in json.load(sys.stdin)["events"]]
sys.exit(0 if all(w in seen for w in ("ready", "stale", "fresh", "base merged")) else print(seen) or 1)' || { echo "stacked_tasks: B's events don't record ready, stale, fresh and base merged"; return 1; }
  sleep 0.5; snap "$w" stacked_tasks >/dev/null
  stop_agents
}

scenario merge_claims_ready M4
merge_claims_ready() {
  start_daemon && start_app || { echo "merge_claims_ready line $LINENO"; return 1; }
  local repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/local/claims" agent="$repo_root/tools/mock-agent/mock-agent"
  mkdir -p "$repo/.kanna" && git -C "$repo" init -q -b main || { echo "merge_claims_ready line $LINENO"; return 1; }
  repo="$(cd "$repo" && pwd -P)"
  local gate="$KANNA_STATE_DIR/claims-gate"
  git -C "$repo" config user.email e@e && git -C "$repo" config user.name e
  printf 'touch "%s.testing"\nfor _ in $(seq 600); do [ -e "%s" ] && exit 0; sleep 0.1; done\nexit 1\n' "$gate" "$gate" >"$repo/test.sh"
  printf '{"version": 1, "merge": {"test": "sh test.sh"}}\n' >"$repo/.kanna/config.json"
  printf '.kanna/tmp/\n' >"$repo/.gitignore"
  git -C "$repo" add -A && git -C "$repo" commit -qm first || { echo "merge_claims_ready line $LINENO"; return 1; }
  in_repo() { (cd "$repo" && kanna "$@"); }
  in_repo task new A "hello there" --agent "$agent" >/dev/null && in_repo task new B "hello there" --agent "$agent" --after "$(tid 1)" >/dev/null || { echo "merge_claims_ready line $LINENO"; return 1; }
  local a b; a="$(tid 1)" b="$(tid 2)"
  folder() { raw '{"id":1,"cmd":"tasks","args":{"action":"list"}}' | python3 -c 'import json, sys
r = json.load(sys.stdin)
print(next((t.get("folder") or "" for t in r["shelf"] + r.get("merging", []) if t["id"] == sys.argv[1]), ""))' "$1"; }
  in_repo task start "$a" >/dev/null || { echo "merge_claims_ready: A didn't start"; return 1; }
  local fa fb said; fa="$(folder "$a")"
  echo a >"$fa/a.txt" && git -C "$fa" add a.txt && git -C "$fa" commit -qm a || { echo "merge_claims_ready line $LINENO"; return 1; }
  [[ "$(in_repo task start "$b" 2>&1)" == *"waits for"* ]] || { echo "merge_claims_ready: B started before A was claimed or merged"; return 1; }
  said="$(in_repo task merge "$a" -m "add a" 2>&1)" || { echo "merge_claims_ready: A didn't go into the queue: $said"; return 1; }
  check wait_for 30 test -e "$gate.testing" || { echo "merge_claims_ready: A's tests didn't start"; tail -30 "$out/daemon.log"; return 1; }
  local listed; listed="$(in_repo task list)"
  grep -qE "^$(sid 1) +A +in the batch +1st of 1 · testing" <<<"$listed" || { echo "$listed"; echo "merge_claims_ready: A doesn't show its queue state"; return 1; }
  sed -n '/^Shelf/,$p' <<<"$listed" | grep -E "^$(sid 2) +B " | grep -qvE "blocked|waits for" || { echo "merge_claims_ready: B is still blocked while A is in the queue:"; echo "$listed"; return 1; }
  machine_runners 1
  check wait_for 20 eval '[[ -n "$(folder "$b")" ]]' || { echo "merge_claims_ready: a Shelf runner didn't start B while A is testing"; in_repo task list; return 1; }
  machine_runners 0
  fb="$(folder "$b")"
  check test "$(git -C "$fb" rev-parse HEAD)" == "$(git -C "$fa" rev-parse HEAD)" || { echo "merge_claims_ready: B didn't start on A's branch"; return 1; }
  check test "$(git -C "$repo" log -1 --format=%s main)" == "first" || { echo "merge_claims_ready: A landed before B started"; return 1; }
  touch "$gate"
  check wait_for 60 eval '[[ "$(sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select place from tasks where id = '"'$a'"'")" == done ]]' || { echo "merge_claims_ready: A didn't land"; sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select task, state, doc from merge_queue"; return 1; }
  check wait_for 10 eval 'in_repo task messages "$b" | grep -q "\"A\"'"'"'s work is in main now. Nothing you build on"' || { echo "merge_claims_ready: B didn't hear base-merged"; in_repo task messages "$b"; return 1; }
  stop_agents
}

scenario merge_queue_merged_pipeline M4
merge_queue_merged_pipeline() {
  local me=merge_queue_merged_pipeline
  start_daemon && start_app || { echo "$me line $LINENO"; return 1; }
  local repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/local/merged" agent="$repo_root/tools/mock-agent/mock-agent"
  mkdir -p "$repo" && git -C "$repo" init -q -b main || { echo "$me line $LINENO"; return 1; }
  repo="$(cd "$repo" && pwd -P)"
  git -C "$repo" config user.email e@e && git -C "$repo" config user.name e
  printf '.kanna/tmp/\n' >"$repo/.gitignore"
  git -C "$repo" add -A && git -C "$repo" commit -qm first || { echo "$me line $LINENO"; return 1; }
  in_repo() { (cd "$repo" && kanna "$@"); }
  folder() { raw '{"id":1,"cmd":"tasks","args":{"action":"list"}}' | python3 -c 'import json, sys
r = json.load(sys.stdin)
print(next((t.get("folder") or "" for t in r.get("desk", []) + r["shelf"] + r.get("merging", []) if t["id"] == sys.argv[1]), ""))' "$1"; }
  stages() { sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select group_concat(stage || ':' || verdict, ' ') from (select * from run_stages where run = (select run from merge_queue where task = '$1') order by id)"; }
  landed() { [[ "$(sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select place from tasks where id = '$1'")" == done ]]; }
  in_repo task new Old "hello there" --agent "$agent" >/dev/null && in_repo task new Edits "hello there" --agent "$agent" >/dev/null || { echo "$me line $LINENO"; return 1; }
  local a b fa fb said; a="$(tid 1)" b="$(tid 2)"
  in_repo task start "$a" >/dev/null && fa="$(folder "$a")" && [[ -n "$fa" ]] || { echo "$me: Old didn't start"; return 1; }
  echo a >"$fa/a.txt" && git -C "$fa" add a.txt && git -C "$fa" commit -qm a && in_repo task ready "$a" >/dev/null || { echo "$me line $LINENO"; return 1; }
  check wait_for 20 eval 'in_repo task list | grep -qE "^$(sid 1) +Old +no tests"' || { echo "$me: Old, claimed in a repo with no tests, doesn't say no tests:"; in_repo task list; return 1; }
  said="$(in_repo task merge "$a" -m old 2>&1)" && { echo "$me: Old was queued with no tests anywhere: $said"; return 1; }
  [[ "$said" == *"has no tests for the merge queue"* ]] || { echo "$me: the refusal said: $said"; return 1; }
  mkdir -p "$repo/.kanna/pipelines" && printf 'merge = run git merge --no-ff -m "$KANNA_MERGE_MESSAGE" "$KANNA_MERGE_HEAD"\nmainline = run true\nmerge -[pass]-> mainline\nmainline -[pass]-> done\n' >"$repo/.kanna/pipelines/merge-queue.kojo" || { echo "$me line $LINENO"; return 1; }
  git -C "$repo" add -A && git -C "$repo" commit -qm "main gets a merge-queue pipeline" || { echo "$me line $LINENO"; return 1; }
  [[ ! -e "$fa/.kanna/pipelines/merge-queue.kojo" ]] || { echo "$me: Old's branch has the pipeline, so it doesn't test the bug"; return 1; }
  check wait_for 20 eval 'in_repo task list | grep -qE "^$(sid 1) +Old +ready"' || { echo "$me: Old doesn't say ready once main has a pipeline:"; in_repo task list; return 1; }
  in_repo task start "$b" >/dev/null && fb="$(folder "$b")" && [[ -n "$fb" ]] || { echo "$me: Edits didn't start"; return 1; }
  sed -i '' 's/mainline/branchline/g' "$fb/.kanna/pipelines/merge-queue.kojo" && git -C "$fb" commit -qam "its own pipeline" || { echo "$me line $LINENO"; return 1; }
  said="$(in_repo task merge "$a" -m old 2>&1)" || { echo "$me: Old, made before main had its pipeline, was refused: $said"; return 1; }
  check wait_for 60 landed "$a" || { echo "$me: Old didn't land"; sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select task, state, doc from merge_queue"; return 1; }
  check test "$(stages "$a")" == "merge:pass mainline:pass" || { echo "$me: Old didn't run main's pipeline: $(stages "$a")"; return 1; }
  said="$(in_repo task merge "$b" -m edits 2>&1)" || { echo "$me: Edits was refused: $said"; return 1; }
  check wait_for 60 landed "$b" || { echo "$me: Edits didn't land"; sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select task, state, doc from merge_queue"; return 1; }
  check test "$(stages "$b")" == "merge:pass branchline:pass" || { echo "$me: Edits didn't run its own pipeline: $(stages "$b")"; return 1; }
  grep -q branchline "$repo/.kanna/pipelines/merge-queue.kojo" || { echo "$me: Edits' pipeline isn't in main"; return 1; }
  stop_agents
}

scenario shelf_runners M4
shelf_runners() {
  start_daemon && start_app || { echo "shelf_runners line $LINENO"; return 1; }
  local repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/local/repo" fake="$KANNA_STATE_DIR/agents"
  mkdir -p "$repo/.kanna" "$fake" && git -C "$repo" init -q -b main && git -C "$repo" -c user.email=e@e -c user.name=e commit -q --allow-empty -m first || { echo "shelf_runners line $LINENO"; return 1; }
  ln -s "$repo_root/tools/mock-agent/mock-agent" "$fake/codex"
  repo="$(cd "$repo" && pwd -P)"
  in_repo() { (cd "$repo" && kanna "$@"); }
  runners() { machine_runners "$1"; }
  shelf() { raw '{"id":1,"cmd":"tasks","args":{"action":"list"}}' | python3 -c 'import json, sys
tasks = json.load(sys.stdin)["shelf"]
for t in tasks: print(t["id"], ("asking" if t.get("asked") else "running") if t.get("running") else "stopped:" + (t.get("stopped") or "-") if t.get("folder") else "waiting", t.get("held") or "-", t.get("session") or "-")'; }
  running() { shelf | awk '$2 == "running" || $2 == "asking" { print $1 }' | xargs; }
  counted() { shelf | awk '$2 == "running" { print $1 }' | xargs; }
  of() { shelf | awk -v id="$1" '$1 == id { print $'"$2"' }'; }
  runners 0
  in_repo task new "Work one" "work 3" --agent "$fake/codex" >/dev/null && in_repo task new "Asks" "turn" --agent "$fake/codex" >/dev/null || { echo "shelf_runners line $LINENO"; return 1; }
  in_repo task new "Blocked" "work 1" --agent "$fake/codex" --after $(tid 1) >/dev/null || { echo "shelf_runners line $LINENO"; return 1; }
  for name in Four Five Six; do in_repo task new "Work $name" "work 3" --agent "$fake/codex" >/dev/null || { echo "shelf_runners line $LINENO"; return 1; }; done
  sleep 4
  check test -z "$(running)" || { echo "shelf_runners: shelf.runners 0 ran a task"; shelf; return 1; }
  check test ! -e "$repo/.kanna-worktrees" || { echo "shelf_runners: shelf.runners 0 made a worktree"; return 1; }
  runners 3
  check wait_for 10 eval '[[ "$(running)" == "$(tid 1) $(tid 2) $(tid 4)" ]]' || { echo "shelf_runners: three didn't start in order, skipping the blocked one"; shelf; return 1; }
  local seen="" most=0 now t
  for _ in $(seq 400); do
    now="$(running)"
    (( $(wc -w <<<"$(counted)") > most )) && most=$(wc -w <<<"$(counted)")
    for t in $now; do [[ " $seen " == *" $t "* ]] || seen="$seen $t"; done
    [[ "$(of $(tid 6) 2)" == stopped:* && "$(of $(tid 5) 2)" == stopped:* ]] && break
    sleep 0.1
  done
  check test "$most" -le 3 || { echo "shelf_runners: $most ran at once"; return 1; }
  check test "${seen# }" == "$(tid 1) $(tid 2) $(tid 4) $(tid 5) $(tid 6)" || { echo "shelf_runners: they started as $seen"; shelf; return 1; }
  check test "$(of $(tid 1) 2)" == stopped:finished || { shelf; return 1; }
  check test "$(of $(tid 2) 2)" == asking || { echo "shelf_runners: the task that asked doesn't wait with its dialog open"; shelf; return 1; }
  check test "$(of $(tid 6) 2)" == stopped:finished || { shelf; return 1; }
  check test "$(of $(tid 3) 2)" == waiting || { echo "shelf_runners: the blocked task ran"; shelf; return 1; }
  local asks sid; asks="$(of $(tid 2) 3)" sid="$(of $(tid 1) 4)"
  [[ "$sid" =~ ^[0-9a-f-]{36}$ && "$(kanna read "$(of $(tid 1) 3)")" == *$'\n'"session $sid"$'\n'* ]] || { echo "shelf_runners: $(sid 1)'s session isn't the one it started ($sid)"; kanna read "$(of $(tid 1) 3)"; return 1; }
  local pid; pid="$(pane "$asks" pid)"
  check is "$asks" state running && shows "$asks" "Would you like to run the following command?" || { echo "shelf_runners: the asking agent isn't waiting at its dialog"; kanna read "$asks"; return 1; }
  in_repo task list | placed | grep -qE '^'"$(sid 2)"' +Asks +Shelf +needs you: asked for permission( +codex)?$' || { echo "shelf_runners: task list doesn't say the task asks"; in_repo task list; return 1; }
  raw '{"id":1,"cmd":"tasks","args":{"action":"events","task":"'"$(tid 2)"'"}}' | grep -q '"asked"' || { echo "shelf_runners: that $(sid 2) asked isn't in its events"; return 1; }
  local opened w; opened="$(cd / && kanna "$repo")" && [[ "$opened" =~ ^opened\ (d[0-9]+) ]] || { echo "shelf_runners line $LINENO: $opened"; return 1; }
  w="${BASH_REMATCH[1]}"
  desk() { raw "{\"id\":1,\"cmd\":\"debug.desk\",\"args\":{\"window\":\"$w\"}}" | field "$1"; }
  check wait_for 10 eval '[[ "$(desk shelf)" == "[\"$(tid 1)\", \"$(tid 2)\", \"$(tid 3)\", \"$(tid 4)\", \"$(tid 5)\", \"$(tid 6)\"]" ]]' || { echo "shelf_runners: the rows aren't oldest first"; desk shelf; return 1; }
  check test "$(desk scroll.dots.0.dot)" == idle || { echo "shelf_runners: a task paused at its turn's end lost its status"; desk scroll; return 1; }
  check test "$(desk scroll.dots.1.dot)" == needs-you || { echo "shelf_runners: a task paused asking lost its status"; desk scroll; return 1; }
  in_repo task done $(tid 1) >/dev/null || { echo "shelf_runners line $LINENO"; return 1; }
  check wait_for 10 eval '[[ "$(of $(tid 3) 2)" != waiting ]]' || { echo "shelf_runners: the blocked task didn't run once it was free"; shelf; return 1; }
  [[ "$(kanna task pick $(tid 2))" == "moved $(sid 2) to the Desk: "* ]] || { echo "shelf_runners: the stopped task didn't move to the Shelf"; return 1; }
  check is Asks id "$asks" || { echo "shelf_runners: the started task's pane should keep its ID"; return 1; }
  check is "$asks" pid "$pid" && shows "$asks" "Would you like to run the following command?" || { echo "shelf_runners: the asking task didn't move to the Desk as it was, asking"; kanna read "$asks"; return 1; }
  kanna send-key "$asks" return >/dev/null || { echo "shelf_runners line $LINENO"; return 1; }
  sleep 6
  check is "$asks" state running || { echo "shelf_runners: a task on the Desk was stopped"; return 1; }
  [[ "$(kanna task shelve "$asks")" == "moved $(sid 2) to the Shelf"* ]] || { echo "shelf_runners: the resumed task didn't move back to the Shelf"; return 1; }
  check wait_for 15 eval '[[ "$(of $(tid 2) 2)" == stopped:finished ]]' || { echo "shelf_runners: a task moved to the Shelf idle didn't stop"; shelf; return 1; }
  runners 0
  in_repo task new "Seven" "work 1" --agent "$fake/codex" >/dev/null || { echo "shelf_runners line $LINENO"; return 1; }
  sleep 4
  check test "$(of $(tid 7) 2)" == waiting || { echo "shelf_runners: shelf.runners 0 ran a task"; shelf; return 1; }
  in_repo task done $(tid 7) >/dev/null || { echo "shelf_runners line $LINENO"; return 1; }
  cat >"$fake/present.sh" <<PRESENT
#!/bin/bash
set -e
exec 2>>"$KANNA_STATE_DIR/present.log"
printf '# Change\\n\\nWhat changed, and why.\\n' >notes.md
md="\$("$bin/kanna" open md notes.md | tee "$KANNA_STATE_DIR/opened" | sed -E 's/^opened ([a-z]+-[0-9]+).*/\1/')"
"$bin/kanna" comment notes.md:3 "Why it changed." >/dev/null
long="\$("$bin/kanna" open --tab --cmd 'echo LONG_RUNNING; exec sleep 600' | sed -E 's/^opened ([a-z]+-[0-9]+).*/\1/')"
short="\$("$bin/kanna" open --tab --cmd 'echo SHORT_DONE' | sed -E 's/^opened ([a-z]+-[0-9]+).*/\1/')"
until "$bin/kanna" workspace list --all --json | python3 -c 'import json, sys
def panes(v):
    if isinstance(v, dict):
        if v.get("id") == sys.argv[1]: yield v
        for x in v.values(): yield from panes(x)
    elif isinstance(v, list):
        for x in v: yield from panes(x)
sys.exit(not any(p.get("state") == "exited" for p in panes(json.load(sys.stdin))))' "\$short"; do sleep 0.1; done
"$bin/kanna" focus "\$md" >"$KANNA_STATE_DIR/focused"
"$bin/kanna" zoom "\$md" >/dev/null
echo "\$md \$long \$short" >"$KANNA_STATE_DIR/presented"
PRESENT
  chmod +x "$fake/present.sh"
  in_repo task new "Presents" "run $fake/present.sh" --agent "$fake/codex" >/dev/null || { echo "shelf_runners line $LINENO"; return 1; }
  runners 1
  check wait_for 60 eval '[[ "$(of $(tid 8) 2)" == stopped:finished ]]' || { echo "shelf_runners: the presenting task didn't stop"; shelf; cat "$KANNA_STATE_DIR/present.log"; return 1; }
  local presenter md long short; presenter="$(of $(tid 8) 3)"
  read -r md long short <"$KANNA_STATE_DIR/presented" || { echo "shelf_runners: the agent didn't present"; kanna read "$presenter"; cat "$KANNA_STATE_DIR/present.log"; return 1; }
  check is "$md" type md || { echo "shelf_runners: stopping closed the markdown tab"; kanna workspace list --all; return 1; }
  [[ "$(cat "$KANNA_STATE_DIR/opened")" =~ ^"opened $md in ws-"[0-9]+" ($(sid 8), on the Shelf), tab-"[0-9]+": "[a-z]+$ ]] || { echo "shelf_runners: a held task's open said: $(cat "$KANNA_STATE_DIR/opened")"; return 1; }
  [[ "$(cat "$KANNA_STATE_DIR/focused")" =~ ^"focused $md in ws-"[0-9]+" ($(sid 8), on the Shelf)"$ ]] || { echo "shelf_runners: a held task's focus said: $(cat "$KANNA_STATE_DIR/focused")"; return 1; }
  check is "$long" state exited || { echo "shelf_runners: stopping didn't hang up the running terminal"; kanna workspace list --all; return 1; }
  check is "$short" state exited || { echo "shelf_runners line $LINENO"; return 1; }
  held() { raw '{"id":1,"cmd":"debug.saveState"}' | python3 -c 'import json, sys
w = next(w for w in json.load(sys.stdin)["state"]["parked"] if (w.get("dock") or {}).get("pane") == sys.argv[1])
print(len(w["tabs"]), w.get("focused"), w.get("zoomed"))' "$presenter"; }
  check test "$(held)" == "3 $md $md" || { echo "shelf_runners: the stopped task's layout changed: $(held)"; return 1; }
  runners 0
  local presenter_run long_run; presenter_run="$(pane "$presenter" terminal)" long_run="$(pane "$long" terminal)"
  [[ "$(kanna task pick $(tid 8))" == "moved $(sid 8) to the Desk: "* ]] || { echo "shelf_runners: the presenting task didn't move to the Shelf"; return 1; }
  check wait_for 10 eval '[[ "$(pane Presents terminal)" != "$presenter_run" ]]' || { echo "shelf_runners: the task's agent didn't start again"; return 1; }
  check is Presents id "$presenter" || { echo "shelf_runners: the task's pane should keep its ID"; return 1; }
  check wait_for 10 eval '[[ "$(pane "$long" terminal)" != "$long_run" ]]' || { echo "shelf_runners: the hung-up terminal didn't run again as a new terminal"; kanna workspace list --all; return 1; }
  check wait_for 10 is "$long" state running || { echo "shelf_runners: the hung-up terminal didn't run again"; kanna workspace list --all; return 1; }
  check wait_for 5 shows "$long" LONG_RUNNING || { kanna read "$long"; return 1; }
  check is "$short" state exited || { echo "shelf_runners: a terminal that had exited before the stop ran again"; return 1; }
  local desk8; desk8="$(kanna task activate "$presenter")" && desk8="${desk8##* active on }" && [[ "$desk8" =~ ^d[0-9]+$ ]] || { echo "shelf_runners line $LINENO: $desk8"; return 1; }
  shown() { echo "$(dwin "$desk8" tabs | count) $(dwin "$desk8" focused) $(dwin "$desk8" zoomed)"; }
  check wait_for 5 eval '[[ "$(shown)" == "3 $md $md" ]]' || { echo "shelf_runners: the pulled task doesn't show what it presented: $(shown)"; app_view; return 1; }
  [[ "$(kanna task pick $(tid 2))" == "moved $(sid 2) to the Desk: "* ]] || { echo "shelf_runners line $LINENO"; return 1; }
  kanna task activate $(tid 2) >/dev/null || { echo "shelf_runners line $LINENO"; return 1; }
  check wait_for 5 eval '[[ "$(dwin "$desk8" dock.pane)" == "$(pane Asks id)" ]]' || { echo "shelf_runners: $(sid 2) didn't take $(sid 8)'s place on the Desk"; app_view; return 1; }
  [[ "$(ws $(tid 8) panes)" == *"\"$md\""* && "$(ws $(tid 2) panes)" != *"\"$md\""* ]] || { echo "shelf_runners: $(sid 8)'s tabs aren't in its workspace"; state; return 1; }
  [[ "$(KANNA_TERMINAL="$presenter" kanna open --name after --tab --no-wait)" == "opened "*" (after) in ws-"*" ($(sid 8), on the Desk), tab-"* ]] || { echo "shelf_runners: $(sid 8)'s open went elsewhere"; state; return 1; }
  runners 0
  for name in "Old stopped" "Old new" "New stopped" "New new"; do in_repo task new "$name" "work 1" --agent "$fake/codex" >/dev/null || { echo "shelf_runners line $LINENO"; return 1; }; done
  for t in $(tid 9) $(tid 11); do
    in_repo task start $t >/dev/null || { echo "shelf_runners line $LINENO"; return 1; }
    check wait_for 10 eval '[[ "$(of $t 2)" == running ]]' || { echo "shelf_runners: $t didn't start"; shelf; return 1; }
    in_repo task stop $t >/dev/null || { echo "shelf_runners line $LINENO"; return 1; }
    check wait_for 15 eval '[[ "$(of $t 2)" == stopped:* ]]' || { echo "shelf_runners: $t didn't stop"; shelf; return 1; }
  done
  (cd "$repo" && KANNA_TERMINAL="$(of $(tid 9) 3)" kanna task send $(tid 11) "your turn, newer" >/dev/null && KANNA_TERMINAL="$(of $(tid 11) 3)" kanna task send $(tid 9) "your turn, older" >/dev/null) || { echo "shelf_runners line $LINENO"; return 1; }
  runners 1
  seen="" most=0
  for _ in $(seq 900); do
    now="$(running)"
    (( $(wc -w <<<"$(counted)") > most )) && most=$(wc -w <<<"$(counted)")
    for t in $now; do [[ " $seen " == *" $t "* ]] || seen="$seen $t"; done
    [[ "$(of $(tid 12) 2)" == stopped:* ]] && break
    sleep 0.1
  done
  check test "$most" -le 1 || { echo "shelf_runners: $most ran at once with one runner"; return 1; }
  check test "${seen# }" == "$(tid 9) $(tid 10) $(tid 11) $(tid 12)" || { echo "shelf_runners: they didn't take their turn by age: $seen, not $(tid 9) $(tid 10) $(tid 11) $(tid 12)"; shelf; return 1; }
  for t in $(tid 9) $(tid 11); do
    check wait_for 8 eval 'in_repo task messages '"$t"' | grep -q delivered' || { echo "shelf_runners: $t didn't get its message"; in_repo task messages $t; return 1; }
  done
  ln -s "$repo_root/tools/mock-agent/mock-agent" "$fake/claude"
  clock() { python3 -c 'import time; print(time.time())'; }
  waited() { raw '{"id":1,"cmd":"tasks","args":{"action":"events","task":"'"$1"'"}}' | python3 -c 'import json, sys
print(" ".join(p["command"] for e in json.load(sys.stdin)["events"] if e["what"] == "waiting" for p in (e.get("doc") or {}).get("processes", [])))'; }
  in_repo task new "Background" "background 4" --agent "$fake/claude" >/dev/null && in_repo task new "Wakes" "background 2 wake 4" --agent "$fake/claude" >/dev/null || { echo "shelf_runners line $LINENO"; return 1; }
  runners 3
  check wait_for 10 eval '[[ "$(of $(tid 13) 2)" == running && "$(of $(tid 13) 3)" == term-* ]]' || { echo "shelf_runners: the background task didn't start"; shelf; return 1; }
  local bg; bg="$(of $(tid 13) 3)"
  check wait_for 10 shows "$bg" BACKGROUND_STARTED || { kanna read "$bg"; return 1; }
  check wait_for 5 is "$bg" status idle || { echo "shelf_runners: the background task didn't report idle"; kanna read "$bg"; return 1; }
  sleep 1.5
  check test "$(of $(tid 13) 2)" == running || { echo "shelf_runners: a task idle with its background command running was stopped"; shelf; kanna read "$bg"; return 1; }
  check test "$(waited $(tid 13))" == "sleep 4" || { echo "shelf_runners: why it waits isn't in its events: $(waited $(tid 13))"; return 1; }
  check wait_for 10 shows "$bg" BACKGROUND_EXITED || { kanna read "$bg"; return 1; }
  local exited stopped; exited="$(clock)"
  sleep 5
  check test "$(of $(tid 13) 2)" == running || { echo "shelf_runners: the background task was stopped within the grace"; shelf; return 1; }
  check wait_for 20 eval '[[ "$(of $(tid 13) 2)" == stopped:finished ]]' || { echo "shelf_runners: the background task didn't stop once its command was done"; shelf; return 1; }
  stopped="$(clock)"
  python3 -c 'import sys; sys.exit(not float(sys.argv[2]) - float(sys.argv[1]) >= 8)' "$exited" "$stopped" || { echo "shelf_runners: the background task stopped before the grace passed"; return 1; }
  local wakes; wakes="$(of $(tid 14) 3)"
  check wait_for 30 eval '[[ "$(of $(tid 14) 2)" == stopped:finished ]]' || { echo "shelf_runners: the task woken by its background command didn't stop"; shelf; kanna read "$wakes"; return 1; }
  shows "$wakes" WOKE_DONE || { echo "shelf_runners: the task that worked again within the grace was stopped mid-turn"; kanna read "$wakes"; return 1; }
  local second="$KANNA_AGENTS_HOME/.kanna-v4/repos/local/second"
  mkdir -p "$second/.kanna" && git -C "$second" init -q -b main && git -C "$second" -c user.email=e@e -c user.name=e commit -q --allow-empty -m first || { echo "shelf_runners line $LINENO"; return 1; }
  second="$(cd "$second" && pwd -P)"
  in_second() { (cd "$second" && kanna "$@"); }
  cap() { printf '{"version": 1, "shelf": {"runners": %s}}\n' "$1" >"$second/.kanna/config.json"; }
  sorted() { xargs -n1 | sort | xargs; }
  runners 0
  cap 5
  in_repo task new "First here" "work 3" --agent "$fake/codex" >/dev/null && in_second task new "First there" "work 3" --agent "$fake/codex" >/dev/null || { echo "shelf_runners line $LINENO"; return 1; }
  in_repo task new "Next here" "work 3" --agent "$fake/codex" >/dev/null && in_second task new "Next there" "work 3" --agent "$fake/codex" >/dev/null || { echo "shelf_runners line $LINENO"; return 1; }
  sleep 3
  check test -z "$(running)" || { echo "shelf_runners: a repo's 5 ran tasks past a machine total of 0"; shelf; return 1; }
  runners 2
  seen="" most=0
  for _ in $(seq 600); do
    now="$(running)"
    (( $(wc -w <<<"$(counted)") > most )) && most=$(wc -w <<<"$(counted)")
    for t in $now; do [[ " $seen " == *" $t "* ]] || seen="$seen $t"; done
    [[ "$(of $(tid 18) 2)" == stopped:* ]] && break
    sleep 0.1
  done
  check test "$most" -le 2 || { echo "shelf_runners: $most ran at once across two repos with a machine total of 2"; return 1; }
  check test "${seen# }" == "$(tid 15) $(tid 16) $(tid 17) $(tid 18)" || { echo "shelf_runners: two repos' tasks didn't start oldest first: $seen"; shelf; return 1; }
  runners 0
  cap 1
  for name in Three Four Five; do in_second task new "There $name" "work 3" --agent "$fake/codex" >/dev/null || { echo "shelf_runners line $LINENO"; return 1; }; done
  for name in Three Four; do in_repo task new "Here $name" "work 3" --agent "$fake/codex" >/dev/null || { echo "shelf_runners line $LINENO"; return 1; }; done
  runners 3
  local capped; capped="$(sorted <<<"$(tid 19) $(tid 22) $(tid 23)")"
  check wait_for 10 eval '[[ "$(running | sorted)" == "$capped" ]]' || { echo "shelf_runners: a repo at its cap didn't leave its places to the next repo's newer tasks"; shelf; return 1; }
  most=0
  for _ in $(seq 600); do
    now="$(running)"
    local there=0
    for t in $(tid 19) $(tid 20) $(tid 21); do [[ " $now " == *" $t "* ]] && there=$((there + 1)); done
    (( there > most )) && most=$there
    (( $(wc -w <<<"$now") > 3 )) && { echo "shelf_runners: more ran at once than the machine total: $now"; shelf; return 1; }
    [[ "$(of $(tid 21) 2)" == stopped:* ]] && break
    sleep 0.1
  done
  check test "$most" -eq 1 || { echo "shelf_runners: $most of a repo capped at 1 ran at once"; return 1; }
  check test "$(of $(tid 21) 2)" == stopped:finished || { echo "shelf_runners: the capped repo's last task didn't run"; shelf; return 1; }
  runners 0
  cap 0
  in_second task new "There off" "work 1" --agent "$fake/codex" >/dev/null && in_repo task new "Here on" "work 1" --agent "$fake/codex" >/dev/null || { echo "shelf_runners line $LINENO"; return 1; }
  runners 2
  check wait_for 15 eval '[[ "$(of $(tid 25) 2)" == stopped:finished ]]' || { echo "shelf_runners: a repo set to 0 held up another repo's task"; shelf; return 1; }
  check test "$(of $(tid 24) 2)" == waiting || { echo "shelf_runners: a repo's 0 didn't hold"; shelf; return 1; }
}

scenario shelf_stop_pick M4
shelf_stop_pick() {
  start_daemon && start_app || { echo "shelf_stop_pick line $LINENO"; return 1; }
  local repo fake="$KANNA_STATE_DIR/agents"
  repo="$(e2e_repo stop-pick)" && mkdir -p "$fake/bin" && ln -s "$repo_root/tools/mock-agent/mock-agent" "$fake/bin/codex" || { echo "shelf_stop_pick line $LINENO"; return 1; }
  printf '#!/bin/sh\nKANNA_MOCK_EXIT_DELAY=3 exec %s "$@"\n' "$fake/bin/codex" >"$fake/codex" && chmod +x "$fake/codex" || { echo "shelf_stop_pick line $LINENO"; return 1; }
  in_repo() { (cd "$repo" && kanna "$@"); }
  held() { raw '{"id":1,"cmd":"tasks","args":{"action":"list"}}' | python3 -c 'import json, sys
print(next((t.get("held") or "-" for t in json.load(sys.stdin)["shelf"] if t["id"] == sys.argv[1]), "-"))' "$1"; }
  machine_runners 0
  local opened; opened="$(cd / && kanna "$repo")" && [[ "$opened" =~ ^opened\ d[0-9]+ ]] || { echo "shelf_stop_pick line $LINENO: $opened"; return 1; }
  in_repo task new "Picked" "work 1" --agent "$fake/codex" >/dev/null || { echo "shelf_stop_pick line $LINENO"; return 1; }
  machine_runners 1
  local task agent said session; task="$(tid 1)"
  check wait_for 15 eval '[[ "$(held "$task")" == term-* ]]' || { echo "shelf_stop_pick: the runner didn't start it"; return 1; }
  agent="$(held "$task")"
  check wait_for 20 shows "$agent" "To continue this session" || { echo "shelf_stop_pick: the runner didn't stop it at its turn's end"; kanna read "$agent"; return 1; }
  check is "$agent" state running || { echo "shelf_stop_pick: the agent quit before the pick could land in its stop"; return 1; }
  said="$(kanna read "$agent" | grep -o 'codex resume [0-9a-f-]*' | tail -1)" session="${said##* }"
  [[ "$(kanna task pick "$task")" == "moved $(sid 1) to the Desk: "* ]] || { echo "shelf_stop_pick: the pick mid-stop failed"; return 1; }
  machine_runners 0
  check wait_for 15 shows "$agent" "resumed $session" || { echo "shelf_stop_pick: picked while the Shelf stopped it, its agent didn't start again on the Desk"; kanna read "$agent"; return 1; }
  sleep 6
  check is "$agent" state running || { echo "shelf_stop_pick: its agent isn't running on the Desk"; kanna read "$agent"; return 1; }
  in_repo task list | placed | grep -qE "^$(sid 1) +Picked +Desk" || { echo "shelf_stop_pick: it isn't on the Desk"; in_repo task list; return 1; }
  stop_agents
}

scenario shelf_runner_ask M4
shelf_runner_ask() {
  local repo fake="$KANNA_STATE_DIR/agents"
  repo="$(e2e_repo runner-ask)" && mkdir -p "$fake/bin" && ln -s "$repo_root/tools/mock-agent/mock-agent" "$fake/bin/claude" || { echo "shelf_runner_ask line $LINENO"; return 1; }
  printf '#!/bin/sh\nKANNA_AGENTS_HOME=%s exec %s "$@"\n' "$KANNA_AGENTS_HOME" "$fake/bin/claude" >"$fake/claude" && chmod +x "$fake/claude" || { echo "shelf_runner_ask line $LINENO"; return 1; }
  machine_runners 0
  KANNA_ASK_AFTER=3 start_daemon && start_app || { echo "shelf_runner_ask line $LINENO"; return 1; }
  in_repo() { (cd "$repo" && kanna "$@"); }
  of() { raw '{"id":1,"cmd":"tasks","args":{"action":"list"}}' | python3 -c 'import json, sys
t = next((t for t in json.load(sys.stdin)["shelf"] if t["id"] == sys.argv[1]), {})
print(t.get("held") or "-", "running" if t.get("running") else "stopped:" + (t.get("stopped") or "-") if t.get("folder") else "waiting")' "$1"; }
  questions() { sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select count(*) from messages where recipient = '$1' and sender = 'kanna' and text like '%Another task is waiting for your runner%'"; }
  local opened w; opened="$(cd / && kanna "$repo")" && [[ "$opened" =~ ^opened\ (d[0-9]+) ]] || { echo "shelf_runner_ask line $LINENO: $opened"; return 1; }
  w="${BASH_REMATCH[1]}"
  row() { raw "{\"id\":1,\"cmd\":\"debug.desk\",\"args\":{\"window\":\"$w\"}}" | python3 -c 'import json, sys
print(next((r["sub"] for r in json.load(sys.stdin).get("times", []) if r["task"] == sys.argv[1]), ""))' "$1"; }
  in_repo task new "Holds" "background 120" --agent "$fake/claude" >/dev/null || { echo "shelf_runner_ask line $LINENO"; return 1; }
  machine_runners 1
  local holds; holds="$(tid 1)"
  check wait_for 15 eval '[[ "$(of "$holds")" == "term-"*" running" ]]' || { echo "shelf_runner_ask: the runner didn't start it"; of "$holds"; return 1; }
  local agent; agent="$(of "$holds")" && agent="${agent%% *}"
  check wait_for 20 eval 'in_repo task list | grep -qE "^$(sid 1) +Holds +idle( +claude)? +waiting on sleep$"' || { echo "shelf_runner_ask: kanna task list doesn't say what the runner waits on"; in_repo task list; return 1; }
  check wait_for 5 eval '[[ "$(row "$holds")" == "idle, waiting on sleep · "* ]]' || { echo "shelf_runner_ask: the Desk view's row doesn't say what the runner waits on: $(row "$holds")"; return 1; }
  sleep 5
  check test "$(questions "$holds")" -eq 0 || { echo "shelf_runner_ask: asked with no task waiting for a runner"; in_repo task messages "$holds"; return 1; }
  in_repo task new "Waits" "work 1" --agent "$fake/claude" >/dev/null || { echo "shelf_runner_ask line $LINENO"; return 1; }
  local waits; waits="$(tid 2)"
  check wait_for 15 eval '(( $(questions "$holds") >= 1 ))' || { echo "shelf_runner_ask: the agent holding the runner wasn't asked"; tail -20 "$out/daemon.log"; return 1; }
  check test "$(sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select count(*) from messages where recipient = '$holds' and sender = 'kanna' and text like 'You ended your turn with these still running: sleep 120 (pid %). Another task is waiting for your runner.%kanna task yield%'")" -ge 1 || { echo "shelf_runner_ask: the question doesn't name what runs and the two commands"; return 1; }
  check wait_for 10 shows "$agent" "peer: \[message from kanna\]" || { echo "shelf_runner_ask: the question didn't reach the agent"; kanna read "$agent"; return 1; }
  check wait_for 10 is "$agent" status idle || { kanna read "$agent"; return 1; }
  sleep 2
  check test "$(of "$holds")" == "$agent running" || { echo "shelf_runner_ask: an agent that didn't answer lost its runner"; of "$holds"; return 1; }
  check test "$(of "$waits")" == "- waiting" || { echo "shelf_runner_ask: two ran on one runner"; of "$waits"; return 1; }
  check wait_for 15 eval '(( $(questions "$holds") >= 2 ))' || { echo "shelf_runner_ask: it wasn't asked again"; in_repo task messages "$holds"; return 1; }
  local waited; waited="$(cd "$repo" && KANNA_TERMINAL="$agent" kanna task wait the mockup review)"
  [[ "$waited" == "$(sid 1) keeps its runner, waiting for the mockup review: Kanna asks again in "* ]] || { echo "shelf_runner_ask: kanna task wait said: $waited"; return 1; }
  check wait_for 5 eval 'in_repo task list | grep -qE "^$(sid 1) +Holds +idle( +claude)? +waiting for the mockup review$"' || { echo "shelf_runner_ask: kanna task list doesn't say what it waits for"; in_repo task list; return 1; }
  check wait_for 5 eval '[[ "$(row "$holds")" == "idle, waiting for the mockup review · "* ]]' || { echo "shelf_runner_ask: the Desk view's row doesn't say what it waits for: $(row "$holds")"; return 1; }
  local yielded; yielded="$(cd "$repo" && KANNA_TERMINAL="$agent" kanna task yield)"
  [[ "$yielded" == "$(sid 1) stops when this turn ends and its runner goes to the next task: "* ]] || { echo "shelf_runner_ask: kanna task yield said: $yielded"; return 1; }
  check wait_for 20 eval '[[ "$(of "$holds")" == "$agent stopped:yielded" ]]' || { echo "shelf_runner_ask: the yield didn't stop it"; of "$holds"; kanna read "$agent"; return 1; }
  check wait_for 15 eval '[[ "$(of "$waits")" == "term-"*" "* && "$(of "$waits")" != *waiting ]]' || { echo "shelf_runner_ask: the waiting task didn't get the runner"; of "$waits"; return 1; }
  in_repo task list | grep -qE "^$(sid 1) +Holds +stopped( +claude)? +yielded its runner$" || { echo "shelf_runner_ask: kanna task list doesn't say why it stopped"; in_repo task list; return 1; }
  check wait_for 5 eval '[[ "$(row "$holds")" == "yielded its runner · "* ]]' || { echo "shelf_runner_ask: the Desk view's row doesn't say why it stopped: $(row "$holds")"; return 1; }
  stop_agents
}

scenario merge_queue M4
merge_queue() {
  local repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/local/queue" fake="$KANNA_STATE_DIR/agents"
  mkdir -p "$fake/bin" && ln -s "$repo_root/tools/mock-agent/mock-agent" "$fake/bin/claude"
  printf '#!/bin/sh\nKANNA_AGENTS_HOME=%s exec %s "$@"\n' "$KANNA_AGENTS_HOME" "$fake/bin/claude" >"$fake/claude" && chmod +x "$fake/claude"
  python3 -c 'import json, sys; p = sys.argv[1]; c = json.load(open(p)); c["pipelines"] = {"agents": {"claude": sys.argv[2]}}; json.dump(c, open(p, "w"))' "$KANNA_AGENTS_HOME/.kanna-v4/config.json" "$fake/claude" || { echo "merge_queue line $LINENO"; return 1; }
  start_daemon && start_app || { echo "merge_queue line $LINENO"; return 1; }
  mkdir -p "$repo/.kanna/prompts" && git -C "$repo" init -q -b main || { echo "merge_queue line $LINENO"; return 1; }
  repo="$(cd "$repo" && pwd -P)"
  git -C "$repo" config user.email e@e && git -C "$repo" config user.name e
  cat >"$repo/test.sh" <<'TEST'
if [ -e needs-a.txt ] && [ ! -e a.txt ]; then echo "FAILED: a.txt isn't here, so this wasn't tested on top of A"; exit 1; fi
if [ -e slow ] && [ ! -e .kanna/tmp/slept ]; then touch .kanna/tmp/testing; sleep 15; touch .kanna/tmp/slept; fi
mkdir -p target
if [ -e target/built ]; then echo "warm $(git rev-parse --short HEAD)" >>target/builds; else touch target/built; echo "cold $(git rev-parse --short HEAD)" >>target/builds; fi
exec sh bin/unit
TEST
  cat >"$repo/judge.sh" <<'JUDGE'
log="$(ls -t .kanna/tmp/stage-*.log | head -1)"
echo "judge reads $(basename "$log") on $(git branch --show-current)"
[ -e slow-judge ] && [ ! -e .kanna/tmp/judged-slowly ] && { touch .kanna/tmp/judged-slowly; sleep 30; }
here="$(git branch --show-current)" mine="" others="" failing="$(tr -d '\r' <"$log" | sed -n 's/^test \(.*\) \.\.\. FAILED$/\1/p')"
[ -n "$failing" ] || { printf 'the tests fail before naming a test\n%s\n' "$(tail -3 "$log")" >"$KANNA_ANSWER"; exec "$KANNA_CLI" run done fail; }
if [ -e waits ] && [ ! -e .kanna/tmp/waited ]; then
  touch .kanna/tmp/waited
  KANNA_RUN_WAIT=0 "$KANNA_CLI" run command 'sleep 4; echo the suite on main'
  exit 0
fi
for t in $failing; do
  if sh bin/unit --exact "$t" >/dev/null 2>&1; then others="$others, $t passes alone"; continue; fi
  git checkout -q --detach HEAD^1
  said="$(KANNA_RUN_WAIT=1 "$KANNA_CLI" run command "sleep 2; sh bin/unit --exact $t")"
  while [ "$(printf '%s\n' "$said" | head -1)" = "still running" ]; do echo waited >>.kanna/tmp/waits; said="$(KANNA_RUN_WAIT=1 "$KANNA_CLI" run command --wait)"; done
  if [ "$(printf '%s\n' "$said" | head -1)" = "exit 0" ]; then mine="$mine $t"; else others="$others, $t fails on main too"; fi
  git checkout -q -f "$here"
done
if [ -n "$mine" ]; then printf '%s fails: the branch broke it\nIt passes on main and fails here, alone too.\n' "${mine# }" >"$KANNA_ANSWER"; exec "$KANNA_CLI" run done fail; fi
printf 'tests fail, none of them the branch'"'"'s: %s\n' "${others#, }" >"$KANNA_ANSWER"
exec "$KANNA_CLI" run done pass
JUDGE
  printf 'Judge the merge.\nmock: run sh judge.sh\n' >"$repo/.kanna/prompts/merge-judge.md"
  cat >"$repo/resolve.sh" <<'RESOLVE'
files="$(git diff --name-only --diff-filter=U | tr '\n' ' ')"
files="${files% }"
sleep 3
case " $files " in
  *" clash.txt "*) printf 'clash.txt: main and the branch each rewrite its one line, and both cannot hold\nmain wants "main", the branch wants "gee".\n' >"$KANNA_ANSWER"; exec "$KANNA_CLI" run done fail ;;
esac
for f in $files; do { git show ":2:$f"; git show ":3:$f"; } >"$f"; git add "$f"; done
git commit -q --no-edit --cleanup=strip
printf 'resolved %s: kept both sides\n' "$files" >"$KANNA_ANSWER"
exec "$KANNA_CLI" run done pass
RESOLVE
  printf 'Resolve the merge.\nmock: run sh resolve.sh\n' >"$repo/.kanna/prompts/merge-resolve.md"
  mkdir -p "$repo/bin"
  cat >"$repo/bin/unit" <<'UNIT'
#!/bin/sh
alone=""
[ "$1" = --exact ] && alone="$2"
t() { [ -z "$alone" ] || [ "$alone" = "$1" ]; }
failed=0 out=""
echo "running tests"
if t steady; then echo "test steady ... ok"; fi
if [ -z "$alone" ] && [ -e broken ]; then seq 14000 | sed 's/.*/test noise_& ... ok/'; fi
if t known_broken && [ -e known-broken ]; then echo "test known_broken ... FAILED"; failed=1; fi
if t broken_thing && [ -e broken ]; then echo "test broken_thing ... FAILED"; failed=1; out="---- broken_thing stdout ----
FAILED: broken is here"; fi
if t flaky_thing && [ -e flaky ]; then if [ -z "$alone" ]; then echo "test flaky_thing ... FAILED"; failed=1; else echo "test flaky_thing ... ok"; fi; fi
[ -n "$out" ] && printf '\nfailures:\n\n%s\n\nfailures:\n    broken_thing\n\n' "$out"
if [ "$failed" = 1 ]; then echo "test result: FAILED."; exit 101; fi
echo "test result: ok."
UNIT
  chmod +x "$repo/bin/unit"
  printf 'target/\n.kanna/tmp/\n' >"$repo/.gitignore"
  printf '{"version": 1, "merge": {"test": "sh test.sh"}, "tasks": {"timeout": 5}}\n' >"$repo/.kanna/config.json"
  echo one >"$repo/shared.txt"
  echo one >"$repo/clash.txt"
  echo one >"$repo/clash2.txt"
  mkdir -p "$repo/.kanna/pipelines" && cat >"$repo/.kanna/pipelines/merge-queue.kojo" <<'KOJO'
merge   = run git merge --no-ff -m "$KANNA_MERGE_MESSAGE" "$KANNA_MERGE_HEAD" label "merging"
resolve = agent prompt merge-resolve verdict label "resolving conflicts"
test    = run sh -c "$KANNA_MERGE_TEST" label "testing"
judge   = agent prompt merge-judge verdict label "judging a failure"
merge   -[pass]-> test
merge   -[fail]-> resolve
resolve -[pass]-> test
test    -[pass]-> done
test    -[fail]-> judge
judge   -[pass]-> done
KOJO
  git -C "$repo" add -A && git -C "$repo" commit -qm first || { echo "merge_queue line $LINENO"; return 1; }
  in_repo() { (cd "$repo" && kanna "$@"); }
  local n; for n in A B C D E F G H; do in_repo task new "$n" "say hi" --agent "$fake/claude" >/dev/null || { echo "merge_queue line $LINENO"; return 1; }; done
  for n in 1 2 3 4 5 6 7 8; do kanna task start "$(tid $n)" >/dev/null || { echo "merge_queue line $LINENO"; return 1; }; done
  local a b c d e f g h; a="$(tid 1)" b="$(tid 2)" c="$(tid 3)" d="$(tid 4)" e="$(tid 5)" f="$(tid 6)" g="$(tid 7)" h="$(tid 8)"
  wt() { echo "$repo/.kanna-worktrees/$1"; }
  commit() { local w; w="$(wt "$1")"; shift; (cd "$w" && "$@" && git add -A && git commit -qm "work") ; }
  check wait_for 20 eval '[[ -d "$(wt $d)" && -d "$(wt $e)" && -d "$(wt $f)" && -d "$(wt $g)" && -d "$(wt $h)" ]]' || { echo "merge_queue: the tasks didn't start"; return 1; }
  local opened dw; opened="$(cd / && kanna "$repo")" && [[ "$opened" =~ ^opened\ (d[0-9]+) ]] || { echo "merge_queue line $LINENO: $opened"; return 1; }
  dw="${BASH_REMATCH[1]}"
  desk() { raw "{\"id\":1,\"cmd\":\"debug.desk\",\"args\":{\"window\":\"$dw\"}}" | field "$1"; }
  click() { raw "{\"id\":1,\"cmd\":\"debug.click\",\"args\":{$1,\"window\":\"$dw\"}}" | grep -q '"ok":true'; }
  entries() { desk queue | python3 -c 'import json, sys; print(" ".join(e["task"] + ":" + e["state"] for e in json.load(sys.stdin)))'; }
  raw "{\"id\":1,\"cmd\":\"debug.desk\",\"args\":{\"window\":\"$dw\",\"size\":[1300,900]}}" >/dev/null
  check wait_for 10 eval '[[ "$(desk pages)" == '"'"'["Desk", "Machines", "Builds", "Stats", "Schedules", "Merge queue"]'"'"' ]]' || { echo "merge_queue: the Desk view's fixed tabs"; desk pages; return 1; }
  commit "$a" sh -c 'echo a >a.txt && touch slow' || { echo "merge_queue line $LINENO"; return 1; }
  commit "$b" sh -c 'echo b >b.txt && touch needs-a.txt' || { echo "merge_queue line $LINENO"; return 1; }
  commit "$c" sh -c 'echo c >c.txt && touch broken slow-judge' || { echo "merge_queue line $LINENO"; return 1; }
  commit "$d" sh -c 'echo dee >shared.txt' || { echo "merge_queue line $LINENO"; return 1; }
  commit "$e" sh -c 'echo e >e.txt && touch flaky' || { echo "merge_queue line $LINENO"; return 1; }
  commit "$f" sh -c 'echo f >f.txt && touch waits' || { echo "merge_queue line $LINENO"; return 1; }
  commit "$g" sh -c 'echo gee >clash.txt' || { echo "merge_queue line $LINENO"; return 1; }
  commit "$h" sh -c 'echo aitch >clash2.txt' || { echo "merge_queue line $LINENO"; return 1; }
  echo main >"$repo/shared.txt" && git -C "$repo" commit -qam "main moves" || { echo "merge_queue line $LINENO"; return 1; }
  local said
  echo dirty >>"$(wt $c)/c.txt"
  said="$(in_repo task merge "$c" 2>&1)" && { echo "merge_queue: uncommitted changes went into the queue: $said"; return 1; }
  [[ "$said" == *"uncommitted changes to 1 file (c.txt)"* ]] || { echo "merge_queue: the uncommitted refusal said: $said"; return 1; }
  git -C "$(wt $c)" checkout -q c.txt
  local agent_a; agent_a="$(sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select terminal from tasks where id = '$a'")"
  check wait_for 10 eval '[[ "$(pane "$agent_a" state)" == running ]]' || { echo "merge_queue: A's agent isn't running"; return 1; }
  said="$(in_repo task merge "$a" -m "a: add a" 2>&1)" || { echo "merge_queue: A didn't go into the queue: $said"; return 1; }
  [[ "$said" == *"is next in the merge queue"* ]] || { echo "merge_queue: merging A said: $said"; return 1; }
  said="$(in_repo task merge "$b" 2>&1)" || { echo "merge_queue: B didn't go into the queue: $said"; return 1; }
  [[ "$said" == *"is 2nd in the merge queue, after \"A\""* ]] || { echo "merge_queue: merging B said: $said"; return 1; }
  check wait_for 20 eval '[[ "$(pane "$agent_a" state)" != running ]]' || { echo "merge_queue: A's agent didn't quit at merge"; kanna read "$agent_a"; return 1; }
  local listed; listed="$(in_repo task list)"
  grep -qE "^Merging$" <<<"$listed" && grep -qE " A +(queued|merging|testing) " <<<"$listed" && grep -qE " B +queued +2nd" <<<"$listed" || { echo "merge_queue: the list doesn't show the queue:"; echo "$listed"; return 1; }
  ! sed -n '/^Shelf/,$p' <<<"$listed" | grep -qE " (A|B) " || { echo "merge_queue: queued tasks are still on the Shelf:"; echo "$listed"; return 1; }
  local testing; testing="$(sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select json_extract(doc, '$.worker') from merge_queue where task = '$a'")"
  check wait_for 30 test -e "$testing/.kanna/tmp/testing" || { echo "merge_queue: A's tests didn't start"; tail -30 "$out/daemon.log"; return 1; }
  check test "$(git -C "$repo" log -1 --format=%s main)" == "main moves" || { echo "merge_queue: main moved before A's tests passed"; return 1; }
  check wait_for 10 eval '[[ "$(desk queueCount)" == 2 ]]' || { echo "merge_queue: the Merge queue tab doesn't count 2 in line: $(desk queueCount)"; return 1; }
  check test "$(desk scroll.groups)" == '["Desk", "Shelf"]' || { echo "merge_queue: the Desk tab's groups are $(desk scroll.groups)"; return 1; }
  check test "$(desk shelf)" == "[\"$c\", \"$d\", \"$e\", \"$f\", \"$g\", \"$h\"]" || { echo "merge_queue: the Desk tab's Shelf has $(desk shelf)"; return 1; }
  click '"page":"Merge queue"' || { echo "merge_queue: no Merge queue tab to click"; return 1; }
  check wait_for 10 eval '[[ "$(desk queuePage)" == True && "$(entries)" == "$a:testing $b:queued" ]]' || { echo "merge_queue: the Merge queue tab lists: $(entries)"; return 1; }
  local tester; tester="$(sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select terminal from run_stages where run = (select run from merge_queue where task = '$a') order by id desc limit 1")"
  check wait_for 10 eval '[[ -n "$tester" && "$(desk queueTerminal)" == "$tester" ]]' || { echo "merge_queue: the tab doesn't show A's tester's terminal $tester: $(desk queueTerminal), $(desk queueWaiting)"; return 1; }
  click "\"queue\":\"$b\"" || { echo "merge_queue: no row for B to click"; return 1; }
  check wait_for 5 eval '[[ "$(desk queuePicked)" == "$b" && "$(desk queueTerminal)" == None && "$(desk queueWaiting)" == *"once “A” lands or fails"* ]]' || { echo "merge_queue: clicking B shows: $(desk queuePicked), $(desk queueTerminal), $(desk queueWaiting)"; return 1; }
  click "\"queue\":\"$a\"" || { echo "merge_queue: no row for A to click"; return 1; }
  check wait_for 5 eval '[[ "$(desk queueTerminal)" == "$tester" ]]' || { echo "merge_queue: clicking A didn't show its tester's terminal again: $(desk queueTerminal)"; return 1; }
  local lead; lead="$(desk lead)"
  split() { desk window.root | python3 -c 'import json, sys
def flat(n): return [n["pane"] + ":" + n["type"]] if "pane" in n else [p for c in n["children"] for p in flat(c)]
r = json.load(sys.stdin); print(r.get("split"), " ".join(flat(r)))'; }
  check wait_for 10 eval '[[ -n "$(desk queueEnded | grep -v None)" ]]' || { echo "merge_queue: A's merge ended, but its output isn't above A's tests: $(desk queuePanes)"; return 1; }
  local aended; aended="$(desk queueEnded)"
  check wait_for 5 eval '[[ "$(desk queuePanes.panes)" == "[\"queue-$dw\", \"$aended\", \"$tester\"]" && "$(split)" == "column queue-$dw:queue $aended:term $tester:term" && "$(desk queueEndedLog)" == "──────── merging · passed ────────"* ]]' || { echo "merge_queue: the tab's two panes aren't the window's split: $(desk queuePanes), $(desk window.root)"; return 1; }
  lit() { [[ "$(desk key)" == True ]] && echo "[\"$1\"]" || echo "[]"; }
  check test "$(desk window.focused) $(desk highlighted) $(desk keyboard)" == "queue-$dw $(lit "queue-$dw") queue-$dw" || { echo "merge_queue: clicking a row didn't focus the entries' pane: $(desk window.focused) $(desk highlighted) $(desk keyboard)"; return 1; }
  key down; check test "$(desk queuePicked) $(desk queueTerminal) $(desk keyboard)" == "$b None queue-$dw" || { echo "merge_queue: the down arrow in the entries' pane didn't pick B: $(desk queuePicked), $(desk queueTerminal), $(desk keyboard)"; return 1; }
  key up; check wait_for 5 eval '[[ "$(desk queuePicked) $(desk queueTerminal)" == "$a $tester" ]]' || { echo "merge_queue: the up arrow didn't pick A again: $(desk queuePicked), $(desk queueTerminal)"; return 1; }
  key "cmd+]"; check test "$(desk window.focused) $(desk keyboard)" == "$aended $aended" || { echo "merge_queue: Next Pane from the entries didn't focus the stages that ended: $(desk window.focused) $(desk keyboard)"; return 1; }
  key "cmd+]"; check test "$(desk window.focused) $(desk highlighted) $(desk keyboard) $(desk queueReadOnly)" == "$tester $(lit "$tester") $tester True" || { echo "merge_queue: Next Pane from the entries didn't focus A's terminal: $(desk window.focused) $(desk highlighted) $(desk keyboard) $(desk queueReadOnly)"; return 1; }
  raw '{"id":1,"cmd":"debug.type","args":{"focused":true,"text":"zzqueuetyped"}}' >/dev/null; sleep 0.5
  ! shows "$tester" zzqueuetyped || { echo "merge_queue: typing in the tab reached A's tests"; kanna read "$tester"; return 1; }
  key cmd+shift+return; check wait_for 5 eval '[[ "$(desk window.zoomed) $(desk window.root.pane)" == "$tester $tester" ]]' || { echo "merge_queue: zoom on A's terminal shows: $(desk window.zoomed), $(desk window.root)"; return 1; }
  key "cmd+]"; check wait_for 5 eval '[[ "$(desk window.zoomed) $(desk window.focused) $(desk window.root)" == "$lead $lead None" ]]' || { echo "merge_queue: Next Pane with zoom on didn't show the planner: $(desk window.zoomed), $(desk window.focused), $(desk window.root)"; return 1; }
  key cmd+shift+return; check wait_for 5 eval '[[ "$(desk window.zoomed) $(desk window.focused) $(split)" == "None $lead column queue-$dw:queue $aended:term $tester:term" ]]' || { echo "merge_queue: zoom off didn't bring the panes back: $(desk window.zoomed), $(desk window.focused), $(desk window.root)"; return 1; }
  key "cmd+["; check test "$(desk window.focused)" == "$tester" || { echo "merge_queue: Previous Pane from the planner didn't focus A's terminal: $(desk window.focused)"; return 1; }
  stop_daemon; start_daemon || { echo "merge_queue: the daemon didn't come back"; return 1; }
  check wait_for 60 eval '[[ "$(sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select group_concat(state) from (select state from merge_queue order by queued_at)")" == landed,landed ]]' || { echo "merge_queue: A and B didn't land: $(sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select task, state, doc from merge_queue")"; tail -40 "$out/daemon.log"; return 1; }
  local subjects; subjects="$(git -C "$repo" log --first-parent --format=%s main | head -3 | tr '\n' '|')"
  [[ "$subjects" == "Merge branch '$b': B|Merge branch '$a': a: add a|main moves|" ]] || { echo "merge_queue: main's history is $subjects"; return 1; }
  check test -e "$repo/a.txt" -a -e "$repo/b.txt" || { echo "merge_queue: the main checkout didn't fast-forward"; return 1; }
  check wait_for 20 eval '[[ "$(sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select group_concat(place) from tasks where id in ('"'$a'"', '"'$b'"')")" == done,done ]]' || { echo "merge_queue: landed tasks aren't done"; return 1; }
  check test -z "$(git -C "$repo" branch --list "queue/*")" || { echo "merge_queue: queue branches are left: $(git -C "$repo" branch --list "queue/*")"; return 1; }
  local runs_of="select run from merge_queue where task in ('$a', '$b')"
  check test "$(sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select group_concat(distinct kind) || ' ' || count(*) from run_stages where run in ($runs_of) and verdict != 'interrupted' and stage = 'test'")" == "run 2" || { echo "merge_queue: A and B, whose tests pass, didn't land on a command stage each with no agent"; sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select run, stage, kind, verdict from run_stages"; return 1; }
  check test "$(sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select group_concat(stage || ':' || kind || ':' || verdict, ' ') from (select * from run_stages where run = (select run from merge_queue where task = '$b') and verdict != 'interrupted' order by id)")" == "merge:run:pass test:run:pass" || { echo "merge_queue: B, which merges cleanly, didn't go from the merge straight to the tests with no resolver"; sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select run, stage, kind, verdict from run_stages"; return 1; }
  check test "$(sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select count(*) from run_stages where kind = 'run' and verdict = 'pass' and ended_at - started_at >= 14 and run = (select run from merge_queue where task = '$a')")" -eq 1 || { echo "merge_queue: A's tests, 15s long with tasks.timeout at 5s, didn't run to their end"; sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select run, stage, verdict, ended_at - started_at, doc from run_stages"; return 1; }
  said="$(in_repo task merge "$d" 2>&1)" || { echo "merge_queue: D, which conflicts with main, wasn't taken into the queue: $said"; return 1; }
  [[ "$said" == *"is next in the merge queue"* && "$said" != *conflict* ]] || { echo "merge_queue: merging D said: $said"; return 1; }
  check wait_for 30 eval 'in_repo task list | grep -qE " D +resolving "' || { echo "merge_queue: D never showed resolving"; in_repo task list; return 1; }
  check wait_for 60 eval '[[ "$(sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select state from merge_queue where task = '"'$d'"'")" == landed ]]' || { echo "merge_queue: D, resolved by the mock resolver, didn't land"; sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select id, task, state, run, doc from merge_queue where task = '$d'"; sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select run, stage, kind, verdict, doc from run_stages where run = (select run from merge_queue where task = '$d')"; tail -30 "$out/daemon.log"; return 1; }
  check test "$(sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select group_concat(stage || ':' || kind || ':' || verdict, ' ') from (select * from run_stages where run = (select run from merge_queue where task = '$d') and verdict != 'interrupted' order by id)")" == "merge:run:fail resolve:agent:pass test:run:pass" || { echo "merge_queue: D didn't go merge, resolve, test"; sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select run, stage, kind, verdict from run_stages"; return 1; }
  check test "$(git -C "$repo" show main:shared.txt | tr '\n' ' ')" == "main dee " || { echo "merge_queue: main's shared.txt isn't the resolution: $(git -C "$repo" show main:shared.txt)"; return 1; }
  check test "$(git -C "$repo" log -1 --first-parent --format=%s main)" == "Merge branch '$d': D" || { echo "merge_queue: D's resolved merge isn't main's head: $(git -C "$repo" log -3 --format=%s main)"; return 1; }
  check test "$(sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select json_extract(doc, '$.answers[0].label') || ' | ' || json_extract(doc, '$.answers[0].answer') || ' | ' || json_extract(doc, '$.resolved') || ' | ' || json_extract(doc, '$.merge') from merge_queue where task = '$d'")" == "resolving conflicts | resolved shared.txt: kept both sides | 1 | $(git -C "$repo" rev-parse main)" || { echo "merge_queue: D's entry doesn't keep its resolution and merge commit"; sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select doc from merge_queue where task = '$d'"; return 1; }
  touch "$repo/known-broken" && git -C "$repo" add -A && git -C "$repo" commit -qm "main breaks a test" || { echo "merge_queue line $LINENO"; return 1; }
  said="$(in_repo task merge "$c" 2>&1)" || { echo "merge_queue: C didn't go into the queue: $said"; return 1; }
  said="$(in_repo task merge "$f" 2>&1)" || { echo "merge_queue: F didn't go into the queue: $said"; return 1; }
  said="$(in_repo task merge "$e" 2>&1)" || { echo "merge_queue: E didn't go into the queue: $said"; return 1; }
  click '"page":"Merge queue"' || { echo "merge_queue line $LINENO"; return 1; }
  check wait_for 10 click "\"queue\":\"$c\"" || { echo "merge_queue: no row for C to click"; return 1; }
  local judge_of_c="select terminal from run_stages where stage = 'judge' and run = (select run from merge_queue where task = '$c') order by id desc limit 1"
  check wait_for 60 eval '[[ -n "$(sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "$judge_of_c")" && "$(desk queueTerminal)" == "$(sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "$judge_of_c")" ]]' || { echo "merge_queue: C's judge never showed in the tab: $(desk queueTerminal), $(desk queueWaiting)"; return 1; }
  local cjudge; cjudge="$(desk queueTerminal)"
  check wait_for 10 eval '[[ "$(desk window.root.children.1.children.1.pane)" == "$cjudge" && "$(desk queueEndedLog)" == "──────── merging · passed ────────"*"testing · failed ────────"$'"'"'\n'"'"'"running tests"$'"'"'\n'"'"'"test steady ... ok"* ]]' || { echo "merge_queue: while C's judge works, the tab doesn't show C's tests from their first line above it: $(desk window.root) $(desk queueEndedLog | head -c 400)"; return 1; }
  check wait_for 10 shows "$cjudge" "When you" || { echo "merge_queue: C's judge isn't at work"; kanna read "$cjudge"; return 1; }
  terminal selection "{\"pane\":\"$cjudge\",\"action\":\"select_all\"}" >/dev/null && sleep 3
  check test "$(desk keyboard)" == "$cjudge" || { echo "merge_queue: the hosted judge's terminal lost the keyboard to $(desk keyboard) after the tab refreshed"; return 1; }
  raw "{\"id\":1,\"cmd\":\"debug.key\",\"args\":{\"key\":\"cmd+c\",\"window\":\"$dw\"}}" >/dev/null
  check wait_for 5 eval 'terminal clipboard "{\"pane\":\"$cjudge\"}" | grep -q "When you"' || { echo "merge_queue: Copy in the judge's terminal on the tab copied: $(terminal clipboard "{\"pane\":\"$cjudge\"}")"; return 1; }
  check wait_for 60 eval '[[ "$(sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select state from merge_queue where task = '"'$c'"'")" == failed ]]' || { echo "merge_queue: C's failing tests didn't fail it"; sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select id, task, state, run, doc from merge_queue"; sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select id, state, outcome, doc from runs"; sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select run, stage, verdict, terminal, doc from run_stages"; in_repo task list; ls "$KANNA_STATE_DIR"; return 1; }
  ! git -C "$repo" merge-base --is-ancestor "$(git -C "$(wt $c)" rev-parse HEAD)" main || { echo "merge_queue: the failed entry landed on main"; return 1; }
  listed="$(in_repo task list)"
  grep -qE " C +merge-failed +(claude +)?broken_thing fails: the branch broke it" <<<"$listed" || { echo "merge_queue: C isn't back on the Shelf as merge-failed with its tester's reason:"; echo "$listed"; return 1; }
  ! sed -n '/^Merging/,/^$/p' <<<"$listed" | grep -qE " C " || { echo "merge_queue: the failed entry is still under Merging:"; echo "$listed"; return 1; }
  local failure; failure="$(in_repo task list --json | python3 -c 'import json, sys; t = [t for t in json.load(sys.stdin)["shelf"] if t["id"] == sys.argv[1]][0]; f = t["mergeFailed"]; print(f["verdict"], "|", f["note"].splitlines()[-1])' "$c")"
  [[ "$failure" == "fail | It passes on main and fails here, alone too." ]] || { echo "merge_queue: C's mergeFailed says verdict | note: $failure"; return 1; }
  check test "$(sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select count(*) from messages where recipient = '$c' and sender like 'queue-%' and text like '%didn''t merge: broken_thing fails: the branch broke it.%The log of testing: %test.log.%It stopped at judging a failure:%It passes on main and fails here, alone too.%kanna task merge again%'")" -eq 1 || { echo "merge_queue: C's agent wasn't sent the judge's reasons and the log"; sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select sender, text from messages where recipient = '$c'"; return 1; }
  check grep -q "test broken_thing ... FAILED" "$(wt $c)/.kanna/tmp/$(sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select id from merge_queue where task = '$c'")/test.log" || { echo "merge_queue: the failed tests' log wasn't kept in C's worktree"; return 1; }
  check wait_for 10 eval '[[ "$(entries)" == *"$c:failed $d:landed $b:landed $a:landed" ]]' || { echo "merge_queue: the tab's recent entries are: $(entries)"; return 1; }
  check test -s "$repo/.kanna-worktrees/merge-queue/.kanna/tmp/waits" || { echo "merge_queue: C's judge never had to wait again for a command it asked Kanna to run"; return 1; }
  check wait_for 60 eval '[[ "$(sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select json_extract(doc, '"'"'$.needs'"'"') from merge_queue where task = '"'$f'"'")" == "judge stopped without reporting" ]]' || { echo "merge_queue: F's judge, whose turn ended without a verdict even after it was carried on to report, didn't leave F waiting on you"; sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select id, task, state, run, doc from merge_queue where task = '$f'"; sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select what, by, doc from run_events where run = (select run from merge_queue where task = '$f')"; tail -40 "$out/daemon.log"; return 1; }
  local frun; frun="$(sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select run from merge_queue where task = '$f'")"
  check test "$(sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select count(*) from run_events where run = '$frun' and what = 'resumed' and by = 'daemon' and json_extract(doc, '$.reply') like '%sleep 4; echo the suite on main%It exited 0, and all its output is in %command-3-1.log%'")" -eq 1 || { echo "merge_queue: F's judge ended its turn while its command ran, and wasn't carried on with the command's exit"; sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select what, by, doc from run_events where run = '$frun'"; return 1; }
  check test "$(sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select count(*) from run_events where run = '$frun' and what = 'resumed' and by = 'daemon' and json_extract(doc, '$.reply') like 'Your turn ended, but judge isn''t over: only %run done pass%'")" -eq 1 || { echo "merge_queue: F's judge, whose turn ended with no verdict, wasn't carried on once to report before F needed you"; sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select what, by, doc from run_events where run = '$frun'"; return 1; }
  check grep -q "the suite on main" "$repo/.kanna-worktrees/merge-queue/.kanna/tmp/command-3-1.log" || { echo "merge_queue: the command F's judge asked for didn't run to its end after the judge's turn ended"; return 1; }
  listed="$(in_repo task list)"
  grep -qE " F +needs you +1st · judge stopped without reporting · kanna run resume $frun" <<<"$listed" && grep -qE " E +queued " <<<"$listed" || { echo "merge_queue: the list doesn't show F waiting on you, with E behind it:"; echo "$listed"; return 1; }
  [[ "$(sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select json_extract(doc, '$.told') from merge_queue where task = '$f'")" == *"judge's turn ended without it reporting it was done or what it needs, again after Kanna carried it on once to report"*"Anything it left running in its own shell ended with it."*"kanna run resume $frun"* ]] || { echo "merge_queue: F's entry doesn't say what happened to its judge"; sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select doc from merge_queue where task = '$f'"; return 1; }
  click '"page":"Merge queue"' && check wait_for 10 eval '[[ "$(desk queue | python3 -c "import json, sys; print([e[\"said\"].split(\" · \")[:2] for e in json.load(sys.stdin) if e[\"needs\"]])")" == "[['"'"'needs you'"'"', '"'"'judge stopped without reporting'"'"']]" ]]' || { echo "merge_queue: the tab doesn't show F as needing you: $(desk queue)"; return 1; }
  click "\"queue\":\"$f\"" && check wait_for 10 eval '[[ "$(desk queueTerminal)" == None && "$(desk window.root.children.1.children.1.type)" == md && "$(desk queueDoc)" == "F needs you"*"Its screen ended:"*"Resume carries it on as it is"* && "$(desk queueEndedLog)" == *"testing · failed ────────"$'"'"'\n'"'"'"running tests"*"judging a failure · paused ────────"* ]]' || { echo "merge_queue: picking the paused F shows: $(desk queuePanes), $(desk window.root), $(desk queueDoc | tr '\n' '|'), $(desk queueEndedLog | head -c 600)"; return 1; }
  check wait_for 20 eval 'said="$(in_repo run resume "$frun" "mock: run sh judge.sh" 2>&1)"' || { echo "merge_queue: F's run didn't resume: $said"; return 1; }
  check wait_for 60 eval '[[ "$(sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select state || '"' '"' || json_extract(doc, '"'"'$.answers[0].answer'"'"') || '"' '"' || ifnull(json_extract(doc, '"'"'$.needs'"'"'), '"'-'"') from merge_queue where task = '"'$f'"'")" == "landed tests fail, none of them the branch'"'"'s: known_broken fails on main too -" ]]' || { echo "merge_queue: F, resumed, didn't land on its judge's pass"; sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select id, task, state, run, doc from merge_queue where task = '$f'"; sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select what, by, doc from run_events where run = '$frun'"; tail -40 "$out/daemon.log"; return 1; }
  click '"page":"Desk"' && check wait_for 5 eval '[[ "$(desk page)" == True && "$(desk queuePage)" == False ]]' || { echo "merge_queue: the Desk tab didn't come back"; return 1; }
  check wait_for 10 click "\"shelfLog\":\"$c\"" || { echo "merge_queue: C's Shelf row has no Log"; desk shelf; return 1; }
  check wait_for 10 eval '[[ "$(desk queuePage)" == True && "$(desk queuePicked)" == "$c" && "$(desk window.root.children.1.type)" == term && "$(desk queueTerminal)" == None && "$(desk queueReadOnly)" == True && "$(desk queueLog)" == *"test noise_14000 ... ok"*"test broken_thing ... FAILED"*"judging a failure · failed ────────"*"judge reads"*"RUN_DONE"* ]]' || { echo "merge_queue: C's Log shows: $(desk queuePage), $(desk queuePicked), $(desk queuePanes), $(desk queueLog | tail -c 600), $(desk queueWaiting)"; return 1; }
  check wait_for 10 eval '[[ "$(desk queueTop)" == "──────── judging a failure · failed ────────"$'"'"'\n'"'"'"broken_thing fails: the branch broke it"*"testing · failed ────────"$'"'"'\n'"'"'"running tests"$'"'"'\n'"'"'"test steady ... ok"* ]]' || { echo "merge_queue: C's log doesn't open at its top, the judge's answer, then the tests from their first line: $(desk queueTop | head -c 600)"; return 1; }
  local clog planner; clog="$(desk queuePanes.entry)" planner="$(desk lead)"
  key "cmd+]"; key "cmd+]"; check wait_for 5 eval '[[ "$(desk window.focused) $(desk keyboard)" == "$clog $clog" ]]' || { echo "merge_queue: Next Pane didn't reach C's log: $(desk window.focused) $(desk keyboard)"; return 1; }
  raw '{"id":1,"cmd":"debug.terminal","args":{"action":"select_all"}}' >/dev/null && sleep 3
  check test "$(desk keyboard)" == "$clog" || { echo "merge_queue: C's log lost the keyboard to $(desk keyboard) after the tab refreshed"; return 1; }
  raw "{\"id\":1,\"cmd\":\"debug.key\",\"args\":{\"key\":\"cmd+c\",\"window\":\"$dw\"}}" >/dev/null
  check wait_for 5 eval '[[ "$(terminal clipboard "{\"pane\":\"$planner\"}")" == *$'"'"'\n'"'"'"test noise_7000 ... ok"$'"'"'\n'"'"'* ]]' || { echo "merge_queue: Copy in C's log on the tab copied: $(terminal clipboard "{\"pane\":\"$planner\"}" | head -c 300)"; return 1; }
  local cli; cli="$(in_repo queue log "$c" --stage testing 2>&1)"
  [[ "$(sed -n 2p <<<"$cli")" == "running tests" && "$(grep -c '^test noise_' <<<"$cli")" == 14000 && "$cli" == *"test broken_thing ... FAILED"* ]] || { echo "merge_queue: kanna queue log --stage testing for C printed: $(head -3 <<<"$cli") … $(grep -c '^test noise_' <<<"$cli") noise lines"; return 1; }
  cli="$(in_repo queue log "$c" --stage judge)"
  [[ "$cli" == "──────── judging a failure · failed ────────"*"judge reads"* ]] || { echo "merge_queue: kanna queue log --stage judge for C printed: $cli"; return 1; }
  check test "$(in_repo queue log "$c" | wc -c)" -gt 300000 || { echo "merge_queue: kanna queue log for C isn't whole"; return 1; }
  check wait_for 60 eval '[[ "$(sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select state from merge_queue where task = '"'$e'"'")" == landed ]]' || { echo "merge_queue: E, queued behind the failed C, didn't land"; sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select id, task, state, run, doc from merge_queue"; tail -30 "$out/daemon.log"; return 1; }
  local note; note="$(sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select json_extract(doc, '$.answers[0].verdict') || ' | ' || json_extract(doc, '$.answers[0].answer') from merge_queue where task = '$e'")"
  [[ "$note" == "pass | tests fail, none of them the branch's: known_broken fails on main too, flaky_thing passes alone" ]] || { echo "merge_queue: E landed with verdict | note: $note"; return 1; }
  check test "$(git -C "$repo" log -1 --first-parent --format=%s main)" == "Merge branch '$e': E" || { echo "merge_queue: E isn't main's head"; return 1; }
  check wait_for 10 eval '[[ "$(entries)" == "$e:landed $f:landed $c:failed $d:landed $b:landed $a:landed" && "$(desk queueCount)" == None ]]' || { echo "merge_queue: after E landed the tab lists: $(entries), counting $(desk queueCount)"; return 1; }
  click "\"queue\":\"$e\"" || { echo "merge_queue: no row for E to click"; return 1; }
  check wait_for 10 eval '[[ "$(desk queueLog)" == *"judging a failure · passed ────────"*"tests fail, none of them the branch'"'"'s:"*"test known_broken ... FAILED"* ]]' || { echo "merge_queue: the landed E's log shows: $(desk queueLog)"; return 1; }
  drag "{\"divider\":\"queue-$dw\",\"at\":0.3333}"
  check wait_for 5 eval '[[ "$(desk queueShare)" == 0.3333* ]]' || { echo "merge_queue: dragging the tab's divider to a third left it at $(desk queueShare): $last_drag"; return 1; }
  sleep 1; stop_app; start_app || { echo "merge_queue line $LINENO"; return 1; }
  check wait_for 15 eval '[[ "$(desk queuePage)" == True && "$(desk queueShare)" == 0.3333* && "$(desk window.root.children.0.size)" == 0.3333* && "$(entries)" == "$e:landed $f:landed $c:failed $d:landed $b:landed $a:landed" ]]' || { echo "merge_queue: after a relaunch the tab shows: $(desk queuePage), $(desk queueShare), $(desk window.root), $(entries)"; return 1; }
  check test "$(sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select outcome from runs where id = (select run from merge_queue where task = '$c')")" == failed || { echo "merge_queue: C's failed run isn't recorded as failed"; sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select id, state, outcome, doc from runs"; return 1; }
  check test "$(sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select group_concat(stage || ':' || kind || ':' || verdict, ' ') from (select * from run_stages where run in (select run from merge_queue where task in ('$c', '$e')) order by id)")" == "merge:run:pass test:run:fail judge:agent:fail merge:run:pass test:run:fail judge:agent:pass" || { echo "merge_queue: C and E, whose tests fail, didn't each go from the tests to the judge"; sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select run, stage, kind, verdict from run_stages"; return 1; }
  local builds; builds="$(cat "$repo/.kanna-worktrees/merge-queue/target/builds")"
  [[ "$(grep -c '^cold' <<<"$builds")" == 1 && "$(grep -c '^warm' <<<"$builds")" -ge 3 ]] || { echo "merge_queue: the queue's worktree didn't keep its build between entries:"; echo "$builds"; return 1; }
  rm -f "$repo/known-broken" && echo main >"$repo/clash.txt" && git -C "$repo" add -A && git -C "$repo" commit -qm "main rewrites clash" || { echo "merge_queue line $LINENO"; return 1; }
  said="$(in_repo task merge "$g" 2>&1)" || { echo "merge_queue: G, which conflicts with main, wasn't taken into the queue: $said"; return 1; }
  check wait_for 60 eval '[[ "$(sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select state from merge_queue where task = '"'$g'"'")" == failed ]]' || { echo "merge_queue: G, whose resolver fails, wasn't handed back"; sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select id, task, state, run, doc from merge_queue where task = '$g'"; tail -30 "$out/daemon.log"; return 1; }
  ! git -C "$repo" merge-base --is-ancestor "$(git -C "$(wt $g)" rev-parse HEAD)" main || { echo "merge_queue: G, unresolved, landed on main"; return 1; }
  listed="$(in_repo task list)"
  grep -qE " G +merge-failed +(claude +)?clash.txt: main and the branch each rewrite its one line" <<<"$listed" || { echo "merge_queue: G isn't back on the Shelf as merge-failed with its resolver's reason:"; echo "$listed"; return 1; }
  check test "$(sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select group_concat(stage || ':' || verdict, ' ') from (select * from run_stages where run = (select run from merge_queue where task = '$g') order by id)")" == "merge:fail resolve:fail" || { echo "merge_queue: G's run didn't stop at its resolver"; sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select run, stage, verdict from run_stages"; return 1; }
  check test "$(sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select count(*) from messages where recipient = '$g' and sender like 'queue-%' and text like '%didn''t merge: clash.txt: main and the branch%It conflicts with main in clash.txt.%It stopped at resolving conflicts:%main wants \"main\"%Merge main into your branch, resolve the conflicts%kanna task merge again%'")" -eq 1 || { echo "merge_queue: G's agent wasn't sent the resolver's reasons"; sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select sender, text from messages where recipient = '$g'"; return 1; }
  mkdir -p "$repo/.kanna/pipelines" && printf 'merge = run git merge --no-ff -m "$KANNA_MERGE_MESSAGE" "$KANNA_MERGE_HEAD"\ntest  = run sh test.sh\nmerge -[pass]-> test\ntest  -[pass]-> done\n' >"$repo/.kanna/pipelines/merge-queue.kojo" || { echo "merge_queue line $LINENO"; return 1; }
  echo main >"$repo/clash2.txt" && git -C "$repo" add -A && git -C "$repo" commit -qm "main fails on a conflict" || { echo "merge_queue line $LINENO"; return 1; }
  said="$(in_repo task merge "$h" 2>&1)" || { echo "merge_queue: H wasn't taken into the queue: $said"; return 1; }
  [[ "$said" != *conflict* ]] || { echo "merge_queue: merging H said: $said"; return 1; }
  check wait_for 60 eval '[[ "$(sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select state || '"' | '"' || json_extract(doc, '"'"'$.why'"'"') from merge_queue where task = '"'$h'"'")" == "failed | it conflicts with main in clash2.txt" ]]' || { echo "merge_queue: H, under a pipeline that fails on a conflict, didn't fail as before"; sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select id, task, state, run, doc from merge_queue where task = '$h'"; tail -30 "$out/daemon.log"; return 1; }
  check test "$(sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select group_concat(stage || ':' || verdict, ' ') from run_stages where run = (select run from merge_queue where task = '$h')")" == "merge:fail" || { echo "merge_queue: H's run went past its merge"; return 1; }
  grep -qE " H +merge-failed +(claude +)?it conflicts with main in clash2.txt" <<<"$(in_repo task list)" || { echo "merge_queue: H isn't merge-failed with the conflict"; in_repo task list; return 1; }
  check test -z "$(git -C "$repo/.kanna-worktrees/merge-queue" diff --name-only --diff-filter=U)" || { echo "merge_queue: H's half-done merge was left in the queue's worktree"; return 1; }
  machine_runners 3
  check wait_for 30 eval 'shows "$(sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select terminal from tasks where id = '"'$c'"'")" "message from queue-"' || { echo "merge_queue: C's agent didn't get the queue's message"; local ct; ct="$(sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select terminal from tasks where id = '$c'")"; echo "terminal $ct"; kanna read "$ct"; in_repo task list; in_repo task messages "$c"; cat "$KANNA_AGENTS_HOME/.kanna-v4/config.json"; return 1; }
}

scenario merge_queue_batches M4 900
merge_queue_batches() {
  local repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/local/batches" fake="$KANNA_STATE_DIR/agents" me=merge_queue_batches
  mkdir -p "$fake/bin" && ln -s "$repo_root/tools/mock-agent/mock-agent" "$fake/bin/claude"
  printf '#!/bin/sh\nKANNA_AGENTS_HOME=%s exec %s "$@"\n' "$KANNA_AGENTS_HOME" "$fake/bin/claude" >"$fake/claude" && chmod +x "$fake/claude"
  python3 -c 'import json, sys; p = sys.argv[1]; c = json.load(open(p)); c["pipelines"] = {"agents": {"claude": sys.argv[2]}}; json.dump(c, open(p, "w"))' "$KANNA_AGENTS_HOME/.kanna-v4/config.json" "$fake/claude" || { echo "$me line $LINENO"; return 1; }
  start_daemon && start_app || { echo "$me line $LINENO"; return 1; }
  mkdir -p "$repo/.kanna/prompts" "$repo/.kanna/pipelines" "$repo/.kanna/tmp" && git -C "$repo" init -q -b main || { echo "$me line $LINENO"; return 1; }
  repo="$(cd "$repo" && pwd -P)"
  git -C "$repo" config user.email e@e && git -C "$repo" config user.name e
  cat >"$repo/.kanna/pipelines/merge-queue.kojo" <<'KOJO'
batch   = 4
merge   = run git merge --no-ff -m "$KANNA_MERGE_MESSAGE" "$KANNA_MERGE_HEAD" each entry label "merging"
resolve = agent prompt merge-resolve verdict each entry label "resolving conflicts"
test    = run sh test.sh label "testing"
judge   = agent prompt merge-judge verdict label "judging a failure"
settle  = settle by halves label "narrowing"
merge   -[pass]-> test
merge   -[fail]-> resolve
resolve -[pass]-> test
test    -[pass]-> settle
test    -[fail]-> judge
judge   -> settle
settle  -[fail, max 5]-> merge
settle  -> done
KOJO
  cat >"$repo/test.sh" <<'TEST'
mkdir -p .kanna/tmp
git rev-parse HEAD >>.kanna/tmp/tested
if [ -e slow ] && [ ! -e .kanna/tmp/slept ]; then touch .kanna/tmp/slept; sleep 10; fi
if [ -e slow-3 ] && [ ! -e .kanna/tmp/slept-3 ]; then touch .kanna/tmp/slept-3; sleep 12; fi
if [ -e slow-again ] && [ ! -e broken-11 ] && [ ! -e .kanna/tmp/slept-again ]; then touch .kanna/tmp/slept-again; sleep 8; fi
failed=0
echo "running tests"
echo "test steady ... ok"
for f in known-broken broken-*; do [ -e "$f" ] && { echo "test $f ... FAILED"; failed=1; }; done
if [ "$failed" = 1 ]; then echo "test result: FAILED."; exit 101; fi
echo "test result: ok."
TEST
  cat >"$repo/judge.sh" <<'JUDGE'
mode="$(cat ../../.kanna/tmp/judge-mode 2>/dev/null || echo none)"
report="$("$KANNA_CLI" queue batch 2>&1)"
printf '%s\n' "$report" >.kanna/tmp/batch-report
if printf '%s\n' "$report" | grep -q 'New: 0\.'; then printf 'tests fail, none of them the batch'"'"'s: they fail on main too\n' >"$KANNA_ANSWER"; exec "$KANNA_CLI" run done pass; fi
tab="$(printf '\t')"
case "$mode" in
  right)
    while IFS="$tab" read -r task branch head merge state; do
      [ "$state" = candidate ] && [ "$merge" != - ] || continue
      if git diff --name-only "$merge^1" "$merge" | grep -q '^broken'; then "$KANNA_CLI" queue putback "$task" "broken fails: $branch added it" >>.kanna/tmp/judge-said 2>&1; fi
    done <"$KANNA_MERGE_ENTRIES" ;;
  stall)
    turn="$(cat .kanna/tmp/stalls 2>/dev/null || echo 0)"; turn=$((turn + 1)); echo "$turn" >.kanna/tmp/stalls
    case "$turn" in
      1) set -- 1 3 ;; 2) set -- 2 3 ;; 3) set -- 3 4 ;; 4) set -- 1 2 3 ;; 5) set -- 1 3 4 ;; *) set -- ;;
    esac
    [ $# = 0 ] || "$KANNA_CLI" queue pick "$@" >>.kanna/tmp/judge-said 2>&1 ;;
  wrong)
    if [ ! -e .kanna/tmp/guessed ]; then touch .kanna/tmp/guessed; "$KANNA_CLI" queue putback 1 "a guess" >>.kanna/tmp/judge-said 2>&1; fi ;;
esac
printf 'broken fails: an entry of the batch added it\nIt passes on main.\n' >"$KANNA_ANSWER"
"$KANNA_CLI" run done fail
"$KANNA_CLI" queue putback 1 "too late" >>.kanna/tmp/judge-late 2>&1
exit 0
JUDGE
  printf 'Judge the batch.\nmock: run sh judge.sh\n' >"$repo/.kanna/prompts/merge-judge.md"
  printf 'Resolve the merge.\nmock: run sh resolve.sh\n' >"$repo/.kanna/prompts/merge-resolve.md"
  printf 'printf "cannot resolve\\n" >"$KANNA_ANSWER"\nexec "$KANNA_CLI" run done fail\n' >"$repo/resolve.sh"
  printf 'target/\n.kanna/tmp/\n' >"$repo/.gitignore"
  printf '{"version": 1, "tasks": {"timeout": 5}}\n' >"$repo/.kanna/config.json"
  git -C "$repo" add -A && git -C "$repo" commit -qm first || { echo "$me line $LINENO"; return 1; }
  in_repo() { (cd "$repo" && kanna "$@"); }
  local n count=28
  for n in $(seq $count); do in_repo task new "T$n" "say hi" --agent "$fake/claude" >/dev/null || { echo "$me line $LINENO"; return 1; }; done
  for n in $(seq $count); do kanna task start "$(tid "$n")" >/dev/null || { echo "$me line $LINENO"; return 1; }; done
  local ids=(""); for n in $(seq $count); do ids+=("$(tid "$n")"); done
  wt() { echo "$repo/.kanna-worktrees/${ids[$1]}"; }
  check wait_for 60 eval '[[ -d "$(wt 1)" && -d "$(wt 10)" && -d "$(wt '"$count"')" ]]' || { echo "$me: the tasks didn't start"; return 1; }
  work() { local w; w="$(wt "$1")"; shift; (cd "$w" && "$@" && git add -A && git commit -qm "work"); }
  db() { sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "$1"; }
  qstate() { db "select state from merge_queue where task = '${ids[$1]}' order by queued_at desc limit 1"; }
  merge() { local said; said="$(in_repo task merge "${ids[$1]}" -m "t$1: add it" 2>&1)" || { echo "$me: T$1 didn't go into the queue: $said"; return 1; }; }
  states() { local n out=""; for n in "$@"; do out="$out$(qstate "$n") "; done; echo "${out% }"; }
  dump() { tail -40 "$out/daemon.log"; db "select id, state, doc from merge_batches order by started_at"; db "select task, state, json_extract(doc, '$.why') from merge_queue"; db "select run, stage, instance, kind, verdict from run_stages order by id" | tail -40; }
  local tested="$repo/.kanna-worktrees/merge-queue/.kanna/tmp/tested"
  tests() { wc -l <"$tested" | tr -d ' '; }
  batches() { db "select count(*) from merge_batches"; }
  batch_of() { db "select coalesce(json_extract(doc, '$.batch'), json_extract(doc, '$.was')) from merge_queue where task = '${ids[$1]}' order by queued_at desc limit 1"; }
  for n in $(seq $count); do work "$n" sh -c "echo $n >t$n.txt" || { echo "$me line $LINENO"; return 1; }; done
  local base0; base0="$(git -C "$repo" rev-parse main)"

  local opened dw; opened="$(cd / && kanna "$repo")" && [[ "$opened" =~ ^opened\ (d[0-9]+) ]] || { echo "$me line $LINENO: $opened"; return 1; }
  dw="${BASH_REMATCH[1]}"
  desk() { raw "{\"id\":1,\"cmd\":\"debug.desk\",\"args\":{\"window\":\"$dw\"}}" | field "$1"; }
  raw "{\"id\":1,\"cmd\":\"debug.desk\",\"args\":{\"window\":\"$dw\",\"size\":[1300,900]}}" >/dev/null
  raw "{\"id\":1,\"cmd\":\"debug.click\",\"args\":{\"page\":\"Merge queue\",\"window\":\"$dw\"}}" | grep -q '"ok":true' || { echo "$me: no Merge queue tab to click"; return 1; }
  work 1 touch slow || { echo "$me line $LINENO"; return 1; }
  merge 1 && merge 2 && merge 3 && merge 4 || return 1
  check wait_for 60 test -e "$repo/.kanna-worktrees/merge-queue/.kanna/tmp/slept" || { echo "$me: the first batch's test didn't start"; dump; return 1; }
  check test "$(states 1 2 3 4)" == "testing testing testing testing" || { echo "$me: the 4 aren't one batch under test: $(states 1 2 3 4)"; dump; return 1; }
  merge 5 || return 1
  local said
  said="$(in_repo queue putback 1 "not the judge" 2>&1)" && { echo "$me: putback was taken from outside the batch's run: $said"; return 1; }
  [[ "$said" == *"only an agent stage of the batch's run"* ]] || { echo "$me: the refusal of putback said: $said"; return 1; }
  local listed; listed="$(in_repo queue list)"
  grep -qE "^batch-[0-9a-f]+  4 tasks on main ${base0:0:8} " <<<"$listed" && grep -qE "in the batch · 3rd of 4" <<<"$listed" || { echo "$me: kanna queue list doesn't show the batch:"; echo "$listed"; return 1; }
  listed="$(in_repo task list)"
  grep -qE " T3 +in the batch +3rd of 4 · testing" <<<"$listed" && grep -qE " T5 +queued +next batch, 1st" <<<"$listed" || { echo "$me: kanna task list doesn't place the tasks in the batch and the next:"; echo "$listed"; return 1; }
  in_repo --json queue list | python3 -c 'import json, sys
b = json.load(sys.stdin)["batches"][0]
assert b["state"] == "open" and len(b["entries"]) == 4 and [e["in"] for e in b["entries"]] == ["candidate"] * 4, b
assert b["candidates"][0]["places"] == [1, 2, 3, 4] and b["candidates"][0]["tip"], b["candidates"]' || { echo "$me: kanna queue list --json has no batch with its candidate"; in_repo --json queue list; return 1; }
  check wait_for 10 eval '[[ "$(desk queueBatch.chain)" == '"'"'["candidate", "candidate", "candidate", "candidate"]'"'"' && "$(desk queueBatch.tally)" == "test 1 of at most 6" && "$(desk queueBatch.candidates.0.shown)" == "all 4" ]]' || { echo "$me: the Merge queue tab doesn't show the batch: $(desk queueBatch)"; return 1; }
  local tester; tester="$(db "select terminal from run_stages where stage = 'test' order by id desc limit 1")"
  check wait_for 10 eval '[[ -n "$tester" && "$(desk queueTerminal)" == "$tester" ]]' || { echo "$me: the tab doesn't show the batch's test terminal $tester: $(desk queueTerminal)"; return 1; }
  snap "$dw" merge-queue-batch >/dev/null
  check wait_for 90 eval '[[ "$(states 1 2 3 4)" == "landed landed landed landed" ]]' || { echo "$me: the batch of 4 didn't land: $(states 1 2 3 4)"; dump; return 1; }
  check test "$(git -C "$repo" log --first-parent --format=%s "$base0..main" | tail -4 | tr '\n' '|')" == "Merge branch '${ids[4]}': t4: add it|Merge branch '${ids[3]}': t3: add it|Merge branch '${ids[2]}': t2: add it|Merge branch '${ids[1]}': t1: add it|" || { echo "$me: main doesn't hold the 4 merge commits:"; git -C "$repo" log --first-parent --format=%s main; return 1; }
  check wait_for 90 eval '[[ "$(qstate 5)" == landed ]]' || { echo "$me: T5, which joined during the test, didn't land in the next batch: $(qstate 5)"; dump; return 1; }
  check test "$(batches) $(tests)" == "2 2" || { echo "$me: 5 entries took $(batches) batches and $(tests) tests, not 2 and 2"; dump; return 1; }
  [[ "$(batch_of 5)" != "$(batch_of 1)" && "$(batch_of 1)" == "$(batch_of 4)" ]] || { echo "$me: T5 was in the first batch"; dump; return 1; }

  touch "$repo/known-broken" && git -C "$repo" add -A && git -C "$repo" commit -qm "main breaks a test" || { echo "$me line $LINENO"; return 1; }
  local broken_main; broken_main="$(git -C "$repo" rev-parse main)"
  merge 6 && merge 7 || return 1
  check wait_for 120 eval '[[ "$(states 6 7)" == "landed landed" ]]' || { echo "$me: with a test broken on main, the batch the judge passed didn't land: $(states 6 7)"; dump; return 1; }
  check test "$(grep -c "^$broken_main$" "$tested")" == 1 || { echo "$me: main was tested $(grep -c "^$broken_main$" "$tested") times, not once"; cat "$tested"; return 1; }
  check test "$(db "select count(*) from run_stages where instance = 'main' and stage = 'test' and verdict = 'fail'")" == 1 || { echo "$me: no testing main visit"; dump; return 1; }
  check test "$(db "select count(*) from queue_tests where tested = '$broken_main' and verdict = 'fail'")" == 1 || { echo "$me: main's failure isn't on record by commit"; db "select * from queue_tests"; return 1; }
  local before; before="$(tests)"
  merge 8 || return 1
  check wait_for 120 eval '[[ "$(qstate 8)" == landed ]]' || { echo "$me: T8 didn't land on a main whose failure is on record: $(qstate 8)"; dump; return 1; }
  check test "$(($(tests) - before))" == 1 || { echo "$me: T8's batch ran $(($(tests) - before)) tests, not 1 (main is on record)"; cat "$tested"; dump; return 1; }
  git -C "$repo" rm -q known-broken && git -C "$repo" commit -qm "main is fixed" || { echo "$me line $LINENO"; return 1; }

  echo right >"$repo/.kanna/tmp/judge-mode"
  work 11 touch broken-11 || { echo "$me line $LINENO"; return 1; }
  work 9 touch slow-again || { echo "$me line $LINENO"; return 1; }
  before="$(tests)"
  merge 9 && merge 10 && merge 11 && merge 12 || return 1
  check wait_for 60 eval '[[ "$(desk queueBatch.chain)" == '"'"'["candidate", "candidate", "putback", "candidate"]'"'"' && "$(desk queueBatch.note)" == "the judge put the 3rd back" ]]' || { echo "$me: the tab doesn't show the judge's putback: $(desk queueBatch)"; dump; return 1; }
  snap "$dw" merge-queue-putback >/dev/null
  check wait_for 150 eval '[[ "$(states 9 10 11 12)" == "landed landed failed landed" ]]' || { echo "$me: the judge's putback didn't land 3 and hand the 3rd back: $(states 9 10 11 12)"; dump; return 1; }
  local fixed_main; fixed_main="$(git -C "$repo" rev-parse "main^{/main is fixed}")"
  check test "$(($(tests) - before)) $(grep -c "^$fixed_main$" "$tested")" == "3 1" || { echo "$me: the putback batch ran $(($(tests) - before)) tests, not 2 and one of main, which had no record"; cat "$tested"; dump; return 1; }
  ! git -C "$repo" merge-base --is-ancestor "$(git -C "$(wt 11)" rev-parse HEAD)" main || { echo "$me: T11, which breaks the tests, landed"; return 1; }
  grep -qE " T11 +merge-failed +(claude +)?broken fails: task-[0-9a-f]+ added it" <<<"$(in_repo task list)" || { echo "$me: T11 isn't merge-failed with the judge's reason:"; in_repo task list; return 1; }
  check test "$(db "select count(*) from messages where recipient = '${ids[11]}' and sender like 'queue-%' and text like '%broken fails: task-% added it%It was the 3rd of 4 in a batch.%The tests failed on all 4%and passed on %without it%which landed.%'")" == 1 || { echo "$me: T11's message doesn't tell of the batch:"; db "select text from messages where recipient = '${ids[11]}'"; return 1; }
  grep -q "only an agent stage of the batch's run" "$repo/.kanna-worktrees/merge-queue/.kanna/tmp/judge-late" || { echo "$me: a putback after the judge reported wasn't refused:"; cat "$repo/.kanna-worktrees/merge-queue/.kanna/tmp/judge-late"; return 1; }

  echo none >"$repo/.kanna/tmp/judge-mode"
  work 15 touch broken-15 || { echo "$me line $LINENO"; return 1; }
  before="$(tests)"
  merge 13 && merge 14 && merge 15 && merge 16 || return 1
  check wait_for 200 eval '[[ "$(states 13 14 15 16)" == "landed landed failed landed" ]]' || { echo "$me: halving didn't find the 3rd: $(states 13 14 15 16)"; dump; return 1; }
  check test "$(($(tests) - before))" == 4 || { echo "$me: halving and the 4th's own batch ran $(($(tests) - before)) tests, not 3 and 1"; cat "$tested"; dump; return 1; }
  [[ "$(batch_of 16)" != "$(batch_of 13)" ]] || { echo "$me: T16 landed in the batch that was narrowed"; dump; return 1; }
  check test "$(db "select group_concat(json_extract(c.value, '$.by') || ':' || json_extract(c.value, '$.verdict'), ' ') from merge_batches b, json_each(b.doc, '$.candidates') c where b.id = '$(batch_of 13)'")" == "start:fail halves:pass halves:fail" || { echo "$me: the narrowed batch's candidates"; dump; return 1; }

  echo wrong >"$repo/.kanna/tmp/judge-mode"
  work 19 touch broken-19 || { echo "$me line $LINENO"; return 1; }
  merge 17 && merge 18 && merge 19 && merge 20 || return 1
  check wait_for 240 eval '[[ "$(states 17 18 19 20)" == "landed landed failed landed" ]]' || { echo "$me: a wrong putback didn't end with the 3rd handed back and the rest landed: $(states 17 18 19 20)"; dump; return 1; }
  check test "$(db "select group_concat(json_extract(c.value, '$.by') || ':' || json_array_length(c.value, '$.entries') || ':' || json_extract(c.value, '$.verdict'), ' ') from merge_batches b, json_each(b.doc, '$.candidates') c where b.id = '$(batch_of 19)'")" == "start:4:fail judge:3:fail halves:1:pass halves:1:fail" || { echo "$me: the wrongly put back batch's candidates"; dump; return 1; }
  [[ "$(batch_of 17)" != "$(batch_of 19)" && "$(batch_of 17)" == "$(batch_of 20)" ]] || { echo "$me: the wrongly put back T17 and T20 didn't land together in the next batch"; dump; return 1; }
  check test "$(db "select count(*) from messages where recipient = '${ids[17]}' and sender like 'queue-%'")" == 0 || { echo "$me: T17, wrongly put back, was blamed"; return 1; }

  work 21 sh -c 'echo a >s.txt; touch slow-3' && work 22 sh -c 'echo b >s.txt' && work 23 sh -c 'echo x >m.txt' || { echo "$me line $LINENO"; return 1; }
  echo main >"$repo/m.txt" && git -C "$repo" add -A && git -C "$repo" commit -qm "main adds m" || { echo "$me line $LINENO"; return 1; }
  merge 21 && merge 22 && merge 23 && merge 24 || return 1
  check wait_for 120 test -e "$repo/.kanna-worktrees/merge-queue/.kanna/tmp/slept-3" || { echo "$me: the conflicts batch's test didn't start"; dump; return 1; }
  check test "$(states 21 22 23 24)" == "testing queued failed testing" || { echo "$me: a conflict with a batch-mate should wait in line and one with main be handed back: $(states 21 22 23 24)"; dump; return 1; }
  grep -qE "conflicts with .T21. in the batch before it: it merges once that has landed" <<<"$(in_repo queue list)" || { echo "$me: T22 doesn't say what it waits for:"; in_repo queue list; return 1; }
  stop_daemon; start_daemon || { echo "$me: the daemon didn't come back mid-test"; return 1; }
  check wait_for 150 eval '[[ "$(states 21 22 23 24)" == "landed failed failed landed" ]]' || { echo "$me: after a restart mid-test the conflicts batch ended: $(states 21 22 23 24)"; dump; return 1; }
  [[ "$(batch_of 22)" != "$(batch_of 21)" ]] || { echo "$me: T22 wasn't tried again in the next batch"; dump; return 1; }
  grep -qE " T23 +merge-failed +(claude +)?cannot resolve" <<<"$(in_repo task list)" || { echo "$me: T23 isn't merge-failed with its resolver's answer:"; in_repo task list; return 1; }

  echo stall >"$repo/.kanna/tmp/judge-mode"
  work 27 touch broken-27 || { echo "$me line $LINENO"; return 1; }
  merge 25 && merge 26 && merge 27 && merge 28 || return 1
  check wait_for 300 eval '[[ "$(states 25 26 27 28)" == "landed landed failed landed" ]]' || { echo "$me: with the loop's max spent, the entries didn't run one at a time: $(states 25 26 27 28)"; dump; return 1; }
  check test "$(db "select group_concat(json_extract(e.value, '$.state'), ' ') from merge_batches b, json_each(b.doc, '$.entries') e where (select count(*) from json_each(b.doc, '$.candidates') c where json_extract(c.value, '$.verdict') = 'fail') = 6")" == "next next next next" || { echo "$me: no batch spent its 6 tests and sent its 4 back to run alone"; dump; return 1; }
  [[ "$(batch_of 25)" != "$(batch_of 26)" && "$(batch_of 26)" != "$(batch_of 28)" ]] || { echo "$me: the spent batch's entries didn't each run alone"; dump; return 1; }
  check test "$(sort "$tested" | uniq -d | grep -vc "^$broken_main$")" == 0 || { echo "$me: a commit was tested twice:"; sort "$tested" | uniq -c; return 1; }
}

scenario merge_queue_batches_own_tests M4
merge_queue_batches_own_tests() {
  local repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/local/owntests" fake="$KANNA_STATE_DIR/agents" me=merge_queue_batches_own_tests
  mkdir -p "$fake/bin" && ln -s "$repo_root/tools/mock-agent/mock-agent" "$fake/bin/claude"
  printf '#!/bin/sh\nKANNA_AGENTS_HOME=%s exec %s "$@"\n' "$KANNA_AGENTS_HOME" "$fake/bin/claude" >"$fake/claude" && chmod +x "$fake/claude"
  python3 -c 'import json, sys; p = sys.argv[1]; c = json.load(open(p)); c["pipelines"] = {"agents": {"claude": sys.argv[2]}}; json.dump(c, open(p, "w"))' "$KANNA_AGENTS_HOME/.kanna-v4/config.json" "$fake/claude" || { echo "$me line $LINENO"; return 1; }
  start_daemon && start_app || { echo "$me line $LINENO"; return 1; }
  mkdir -p "$repo/.kanna/prompts" "$repo/.kanna/pipelines" && git -C "$repo" init -q -b main || { echo "$me line $LINENO"; return 1; }
  repo="$(cd "$repo" && pwd -P)"
  git -C "$repo" config user.email e@e && git -C "$repo" config user.name e
  cat >"$repo/.kanna/pipelines/merge-queue.kojo" <<'KOJO'
batch   = 4
merge   = run git merge --no-ff -m "$KANNA_MERGE_MESSAGE" "$KANNA_MERGE_HEAD" each entry label "merging"
resolve = agent prompt merge-resolve verdict each entry label "resolving conflicts"
test    = run sh -c "$KANNA_MERGE_TEST" label "testing"
judge   = agent prompt merge-judge verdict label "judging a failure"
settle  = settle by halves label "narrowing"
merge   -[pass]-> test
merge   -[fail]-> resolve
resolve -[pass]-> test
test    -[pass]-> settle
test    -[fail]-> judge
judge   -> settle
settle  -[fail, max 5]-> merge
settle  -> done
KOJO
  printf 'mkdir -p .kanna/tmp\ngit rev-parse HEAD >>.kanna/tmp/tested\nfor f in broken-*; do [ -e "$f" ] && { echo "test $f ... FAILED"; exit 101; }; done\necho "test result: ok."\n' >"$repo/test.sh"
  printf 'echo "$KANNA_MERGE_ENTRIES" >.kanna/tmp/entries-path\ncp "$KANNA_MERGE_ENTRIES" .kanna/tmp/entries-seen\nprintf "broken fails\\n" >"$KANNA_ANSWER"\nexec "$KANNA_CLI" run done fail\n' >"$repo/judge.sh"
  printf 'printf "cannot resolve\\n" >"$KANNA_ANSWER"\nexec "$KANNA_CLI" run done fail\n' >"$repo/resolve.sh"
  printf 'Judge the batch.\nmock: run sh judge.sh\n' >"$repo/.kanna/prompts/merge-judge.md"
  printf 'Resolve the merge.\nmock: run sh resolve.sh\n' >"$repo/.kanna/prompts/merge-resolve.md"
  printf 'target/\n.kanna/tmp/\n' >"$repo/.gitignore"
  printf '{"version": 1, "merge": {"test": "sh test.sh"}, "tasks": {"timeout": 5}}\n' >"$repo/.kanna/config.json"
  git -C "$repo" add -A && git -C "$repo" commit -qm first || { echo "$me line $LINENO"; return 1; }
  in_repo() { (cd "$repo" && kanna "$@"); }
  local n count=5
  for n in $(seq $count); do in_repo task new "T$n" "say hi" --agent "$fake/claude" >/dev/null || { echo "$me line $LINENO"; return 1; }; done
  for n in $(seq $count); do kanna task start "$(tid "$n")" >/dev/null || { echo "$me line $LINENO"; return 1; }; done
  local ids=(""); for n in $(seq $count); do ids+=("$(tid "$n")"); done
  wt() { echo "$repo/.kanna-worktrees/${ids[$1]}"; }
  check wait_for 60 eval '[[ -d "$(wt 1)" && -d "$(wt '"$count"')" ]]' || { echo "$me: the tasks didn't start"; return 1; }
  work() { local w; w="$(wt "$1")"; shift; (cd "$w" && "$@" && git add -A && git commit -qm "work"); }
  db() { sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "$1"; }
  qstate() { db "select state from merge_queue where task = '${ids[$1]}' order by queued_at desc limit 1"; }
  why() { db "select json_extract(doc, '$.why') from merge_queue where task = '${ids[$1]}' order by queued_at desc limit 1"; }
  merge() { local said; said="$(in_repo task merge "${ids[$1]}" -m "t$1: add it" 2>&1)" || { echo "$me: T$1 didn't go into the queue: $said"; return 1; }; }
  states() { local n out=""; for n in "$@"; do out="$out$(qstate "$n") "; done; echo "${out% }"; }
  dump() { tail -40 "$out/daemon.log"; db "select id, state, doc from merge_batches order by started_at"; db "select task, state, json_extract(doc, '$.why') from merge_queue"; db "select run, stage, instance, kind, verdict from run_stages order by id" | tail -40; }
  batch_of() { db "select coalesce(json_extract(doc, '$.batch'), json_extract(doc, '$.was')) from merge_queue where task = '${ids[$1]}' order by queued_at desc limit 1"; }
  local worker="$repo/.kanna-worktrees/merge-queue"
  local weak='{"version": 1, "merge": {"test": "true"}, "tasks": {"timeout": 5}}' other='{"version": 1, "merge": {"test": "sh other.sh"}, "tasks": {"timeout": 5}}'

  work 1 sh -c "echo '$weak' >.kanna/config.json; echo x >m.txt" && work 2 touch broken-2 || { echo "$me line $LINENO"; return 1; }
  echo main >"$repo/m.txt" && git -C "$repo" add -A && git -C "$repo" commit -qm "main adds m" || { echo "$me line $LINENO"; return 1; }
  merge 1 && merge 2 || return 1
  check wait_for 150 eval '[[ ! "$(states 1 2)" =~ queued|testing|landing ]]' || { echo "$me: T1 and T2 didn't leave the queue: $(states 1 2)"; dump; return 1; }
  check test "$(states 1 2)" == "failed failed" || { echo "$me: T2, which breaks main's merge.test, was tested under the merge.test of T1, which didn't land: $(states 1 2)"; dump; return 1; }
  ! git -C "$repo" merge-base --is-ancestor "$(git -C "$(wt 2)" rev-parse HEAD)" main || { echo "$me: T2, which breaks the tests, landed"; return 1; }
  check test "$(why 1) | $(why 2)" == "cannot resolve | broken fails" || { echo "$me: T1 and T2 were handed back for: $(why 1) | $(why 2)"; dump; return 1; }
  [[ "$(batch_of 1)" != "$(batch_of 2)" ]] || { echo "$me: T1, which changes merge.test, shared a batch with T2"; dump; return 1; }
  check test "$(db "select json_array_length(doc, '$.entries') from merge_batches where id = '$(batch_of 1)'")" == 1 || { echo "$me: T1's batch wasn't a batch of one"; dump; return 1; }
  local entries; entries="$(cat "$worker/.kanna/tmp/entries-path")"
  [[ "$entries" == "$repo/.git/kanna/merge-queue/entries/$(batch_of 2).tsv" ]] || { echo "$me: KANNA_MERGE_ENTRIES was $entries, not a file under the repo's git folder"; return 1; }
  grep -qE "^${ids[2]}	[^	]+	[0-9a-f]{40}	[0-9a-f]{40}	candidate$" "$worker/.kanna/tmp/entries-seen" || { echo "$me: the judge didn't read T2's line in the entries file:"; cat "$worker/.kanna/tmp/entries-seen"; return 1; }
  check test ! -e "$entries" -a ! -e "$worker/.kanna/tmp/merge-entries.tsv" || { echo "$me: an entries file is left behind, or is in the checkout"; return 1; }

  work 3 sh -c 'echo 3 >t3.txt' && work 5 sh -c 'echo 5 >t5.txt' || { echo "$me line $LINENO"; return 1; }
  work 4 sh -c "echo '$other' >.kanna/config.json; printf 'mkdir -p .kanna/tmp\ngit rev-parse HEAD >>.kanna/tmp/other\n' >other.sh" || { echo "$me line $LINENO"; return 1; }
  local before; before="$(wc -l <"$worker/.kanna/tmp/tested" | tr -d ' ')"
  merge 3 && merge 4 && merge 5 || return 1
  check wait_for 150 eval '[[ "$(states 3 4 5)" == "landed landed landed" ]]' || { echo "$me: T3, T4 (which changes merge.test) and T5 didn't land: $(states 3 4 5)"; dump; return 1; }
  [[ "$(batch_of 3)" != "$(batch_of 4)" && "$(batch_of 4)" != "$(batch_of 5)" ]] || { echo "$me: T4, which changes merge.test, shared a batch"; dump; return 1; }
  check test "$(($(wc -l <"$worker/.kanna/tmp/tested" | tr -d ' ') - before)) $(wc -l <"$worker/.kanna/tmp/other" | tr -d ' ')" == "1 2" || { echo "$me: T3 should be tested by main's merge.test, T4 by its own and T5 by T4's, now main's"; cat "$worker/.kanna/tmp/tested" "$worker/.kanna/tmp/other"; dump; return 1; }
}

origin_queue() {
  local fake="$KANNA_STATE_DIR/agents" n
  repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/local/$me" bare="$KANNA_STATE_DIR/origin.git" other="$KANNA_STATE_DIR/other"
  mkdir -p "$fake/bin" && ln -s "$repo_root/tools/mock-agent/mock-agent" "$fake/bin/claude"
  printf '#!/bin/sh\nKANNA_AGENTS_HOME=%s exec %s "$@"\n' "$KANNA_AGENTS_HOME" "$fake/bin/claude" >"$fake/claude" && chmod +x "$fake/claude"
  start_daemon && start_app || return 1
  git init -q --bare -b main "$bare" && mkdir -p "$repo/.kanna" && git -C "$repo" init -q -b main || return 1
  repo="$(cd "$repo" && pwd -P)"
  git -C "$repo" config user.email e@e && git -C "$repo" config user.name e
  printf 'target/\n.kanna/tmp/\n' >"$repo/.gitignore"
  printf '{"version": 1, "merge": {"test": "sh test.sh"}, "tasks": {"timeout": 5}}\n' >"$repo/.kanna/config.json"
  printf 'mkdir -p .kanna/tmp\ngit rev-parse HEAD >>.kanna/tmp/tested\nif [ -e slow ] && [ ! -e .kanna/tmp/slept ]; then touch .kanna/tmp/slept; sleep 8; fi\necho "test result: ok."\n' >"$repo/test.sh"
  echo one >"$repo/clash.txt"
  git -C "$repo" add -A && git -C "$repo" commit -qm first && git -C "$repo" remote add origin "$bare" && git -C "$repo" push -q -u origin main && git -C "$repo" remote set-head origin main || return 1
  git clone -q "$bare" "$other" && git -C "$other" config user.email o@o && git -C "$other" config user.name o || return 1
  for n in $(seq "$1"); do (cd "$repo" && kanna task new "T$n" "say hi" --agent "$fake/claude") >/dev/null && kanna task start "$(tid "$n")" >/dev/null || return 1; done
  for n in $(seq "$1"); do wait_for 60 test -e "$repo/.kanna-worktrees/$(tid "$n")/test.sh" || { echo "T$n didn't start"; return 1; }; done
}
origin_tab() {
  local opened; opened="$(cd / && kanna "$repo")" && [[ "$opened" =~ ^opened\ (d[0-9]+) ]] || { echo "$me: the Desk didn't open: $opened"; return 1; }
  dw="${BASH_REMATCH[1]}"
  raw "{\"id\":1,\"cmd\":\"debug.desk\",\"args\":{\"window\":\"$dw\",\"size\":[1300,900]}}" >/dev/null
  origin_click '"page":"Merge queue"' || { echo "$me: no Merge queue tab to click"; return 1; }
}
origin_click() { raw "{\"id\":1,\"cmd\":\"debug.click\",\"args\":{$1,\"window\":\"$dw\"}}" | grep -q '"ok":true'; }
origin_desk() { raw "{\"id\":1,\"cmd\":\"debug.desk\",\"args\":{\"window\":\"$dw\"}}" | field "$1"; }
origin_line() { [[ "$(origin_desk queueOrigin)" == $1 ]]; }
origin_rows() { origin_desk queue | python3 -c 'import json, sys; print("\n".join(e["name"] + ": " + e["said"] for e in json.load(sys.stdin)))'; }
origin_shot() { [[ -z "${ORIGIN_SHOTS:-}" ]] || kanna screenshot --window "$dw" -o "$ORIGIN_SHOTS/$1.png" >/dev/null; }
origin_work() { local w; w="$repo/.kanna-worktrees/$(tid "$1")"; shift; (cd "$w" && "$@" && git add -A && git commit -qm work); }
origin_merge() { (cd "$repo" && kanna task merge "$(tid "$1")" -m "t$1: work") >/dev/null; }
origin_theirs() { (cd "$other" && git pull -q && "$@" && git add -A && git commit -qm theirs && git push -q origin main); }
origin_away() { git -C "$repo" config url.http://127.0.0.1:1/.insteadOf "$bare"; }
origin_back() { git -C "$repo" config --unset url.http://127.0.0.1:1/.insteadOf; }
origin_queue_says() { (cd "$repo" && kanna queue list) | grep -q -- "$1"; }
origin_state() { sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select state from merge_queue where task = '$(tid "$1")' and json_extract(doc, '$.join') is null order by queued_at desc limit 1"; }
origin_landed() { [[ "$(origin_state "$1")" == landed ]]; }
origin_has() { git -C "$bare" cat-file -e "main:$1"; }
origin_settled() { ! git -C "$repo" rev-parse -q --verify refs/kanna/stand-in >/dev/null && [[ "$(git -C "$repo" rev-parse main)" == "$(git -C "$bare" rev-parse main)" ]]; }
origin_dump() { (cd "$repo" && kanna queue list); git -C "$bare" log --oneline --graph main | head; git -C "$repo" for-each-ref refs/heads/main refs/remotes refs/kanna; grep "merge queue\|origin\|queue-\|batch-" "$out/daemon.log" | grep -F "$repo" | tail -30; }

scenario merge_queue_lands_on_origin M4
merge_queue_lands_on_origin() {
  local me=merge_queue_lands_on_origin repo bare other dw
  origin_queue 2 || { echo "$me: no queue to test"; return 1; }
  local worker="$repo/.kanna-worktrees/merge-queue"
  echo mine >"$repo/mine.txt" && git -C "$repo" add -A && git -C "$repo" commit -qm "only here" || return 1
  origin_work 1 touch slow one.txt && origin_merge 1 || { echo "$me: T1 didn't go into the queue"; return 1; }
  check wait_for 60 test -e "$worker/.kanna/tmp/slept" || { echo "$me: T1's tests didn't start"; origin_dump; return 1; }
  origin_theirs touch theirs.txt || { echo "$me line $LINENO"; return 1; }
  check wait_for 90 origin_landed 1 || { echo "$me: T1 didn't land after origin's main moved under it: $(origin_state 1)"; origin_dump; return 1; }
  check origin_has one.txt && check origin_has theirs.txt || { echo "$me: origin's main lacks a side"; origin_dump; return 1; }
  ! origin_has mine.txt || { echo "$me: a commit only on the local main got in"; return 1; }
  [[ "$(tail -1 "$worker/.kanna/tmp/tested")" == "$(git -C "$bare" rev-parse main)" ]] || { echo "$me: what landed isn't what was tested last"; return 1; }
  [[ "$(git -C "$repo" log -1 --format=%s main)" == "only here" ]] || { echo "$me: the checkout's own commit was moved"; return 1; }
  git -C "$repo" reset -q --hard origin/main
  printf '#!/bin/sh\necho "main is protected" >&2\nexit 1\n' >"$bare/hooks/pre-receive" && chmod +x "$bare/hooks/pre-receive"
  origin_work 2 touch two.txt && origin_merge 2 || { echo "$me: T2 didn't go into the queue"; return 1; }
  check wait_for 60 origin_queue_says "main is protected" || { echo "$me: the queue doesn't say what origin refused"; origin_dump; return 1; }
  ! origin_landed 2 && ! origin_has two.txt || { echo "$me: T2 landed though origin refused it"; return 1; }
  origin_tab || return 1
  check wait_for 20 eval '[[ "$(origin_rows)" == "T2: needs you · origin refuses the push to main: "*"main is protected"* ]]' || { echo "$me: the tab doesn't say what origin refused: $(origin_rows)"; return 1; }
  origin_line None || { echo "$me: the refusal is said twice: $(origin_desk queueOrigin)"; return 1; }
  origin_shot refused
  rm "$bare/hooks/pre-receive"
  origin_click '"queue":"'"$(tid 2)"'","resume":true' || { echo "$me: T2's row has no Try again"; return 1; }
  check wait_for 60 origin_landed 2 && check origin_has two.txt || { echo "$me: T2 didn't land once origin took it"; origin_dump; return 1; }
  check wait_for 20 origin_settled || { echo "$me: a clean checkout didn't follow origin's main"; origin_dump; return 1; }
}

scenario task_start_fetches_main M4
task_start_fetches_main() {
  local me=task_start_fetches_main fake="$KANNA_STATE_DIR/agents" other="$KANNA_STATE_DIR/other" go="$KANNA_STATE_DIR/go" asked="$KANNA_STATE_DIR/asked"
  local repo bare id folder was now n
  mkdir -p "$fake/bin" && ln -s "$repo_root/tools/mock-agent/mock-agent" "$fake/bin/claude"
  printf '#!/bin/sh\nKANNA_AGENTS_HOME=%s exec %s "$@"\n' "$KANNA_AGENTS_HOME" "$fake/bin/claude" >"$fake/claude" && chmod +x "$fake/claude"
  cloned() {
    repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/local/$1" bare="$KANNA_STATE_DIR/$1.git"
    mkdir -p "$repo" && repo="$(cd "$repo" && pwd -P)" && git init -q --bare -b main "$bare" && git -C "$repo" init -q -b main || return 1
    git -C "$repo" config user.email e@e && git -C "$repo" config user.name e && echo one >"$repo/f" && git -C "$repo" add f && git -C "$repo" commit -qm first || return 1
    git -C "$repo" remote add origin "$bare" && git -C "$repo" push -q -u origin main && git -C "$repo" remote set-head origin main
  }
  cloned moved || { echo "$me line $LINENO"; return 1; }
  git clone -q "$bare" "$other" && git -C "$other" config user.email o@o && git -C "$other" config user.name o || { echo "$me line $LINENO"; return 1; }
  start_daemon && start_app || { echo "$me line $LINENO"; return 1; }
  heard() { (cd "$repo" && kanna task messages "$id") | grep -c "Origin's main\|origin/main"; }
  term_of() { raw '{"id":1,"cmd":"tasks","args":{"action":"list"}}' | python3 -c 'import json, sys
print([t for t in json.load(sys.stdin)["shelf"] if t["id"] == sys.argv[1]][0].get("held") or "-")' "$id"; }
  begin() {
    (cd "$repo" && kanna task new "T$1" "say hi" --agent "$fake/claude") >/dev/null && id="$(tid "$1")" && kanna task start "$id" >/dev/null || return 1
    folder="$repo/.kanna-worktrees/$id"
    test -e "$folder/f"
  }

  printf '#!/bin/sh\necho asked >>"%s"\nuntil [ -e "%s" ]; do sleep 0.1; done\nexec git-upload-pack "$@"\n' "$asked" "$go" >"$KANNA_STATE_DIR/slow" && chmod +x "$KANNA_STATE_DIR/slow"
  git -C "$repo" config remote.origin.uploadpack "$KANNA_STATE_DIR/slow"
  was="$(git -C "$repo" rev-parse origin/main)"
  (cd "$other" && echo two >g && git add g && git commit -qm two && git push -q origin main) || { echo "$me line $LINENO"; return 1; }
  now="$(git -C "$bare" rev-parse main)"
  begin 1 || { echo "$me: a task didn't start while origin was slow"; tail -20 "$out/daemon.log"; return 1; }
  check test "$(git -C "$folder" rev-parse HEAD)" == "$was" || { echo "$me: it didn't start from main as last heard"; return 1; }
  check wait_for 20 unwrapped "$(term_of)" "s main is being fetched: your worktree is at ${was:0:8}" || { echo "$me: its opening words don't say main is being fetched"; kanna read "$(term_of)"; return 1; }
  begin 2 || { echo "$me: a second task didn't start"; return 1; }
  check test "$(git -C "$repo" rev-parse origin/main)" == "$was" && check test "$(heard)" -eq 0 || { echo "$me: the fetch ended before it could"; return 1; }
  check test "$(wc -l <"$asked")" -eq 1 || { echo "$me: two starts at once asked origin $(wc -l <"$asked") times"; return 1; }
  touch "$go"
  for n in 1 2; do
    id="$(tid "$n")" folder="$repo/.kanna-worktrees/$(tid "$n")"
    check wait_for 20 unwrapped "$(term_of)" "[message from kanna] Origin's main is fetched: origin/main moved to ${now:0:8}, 1 commit your worktree doesn't have" || { echo "$me: T$n's agent didn't hear that main moved"; (cd "$repo" && kanna task messages "$id"); kanna read "$(term_of)"; return 1; }
    check test "$(git -C "$folder" rev-parse HEAD)" == "$was" || { echo "$me: Kanna moved T$n's worktree itself"; return 1; }
  done
  (cd "$folder" && git merge -q --ff-only origin/main) && check test "$(git -C "$folder" rev-parse HEAD)" == "$now" || { echo "$me: the command didn't bring main's commit in"; return 1; }
  sleep 1
  check test "$(heard)" -eq 1 || { echo "$me: T2 was told more than once"; (cd "$repo" && kanna task messages "$id"); return 1; }

  cloned still || { echo "$me line $LINENO"; return 1; }
  printf '#!/bin/sh\nsleep 2\nexec git-upload-pack "$@"\n' >"$KANNA_STATE_DIR/slow"
  git -C "$repo" config remote.origin.uploadpack "$KANNA_STATE_DIR/slow"
  begin 3 || { echo "$me: T3 didn't start"; return 1; }
  check wait_for 20 unwrapped "$(term_of)" "main is fetched and hasn't moved" || { echo "$me: T3 wasn't told main hasn't moved"; kanna read "$(term_of)"; return 1; }

  cloned away && git -C "$repo" config url.http://127.0.0.1:1/.insteadOf "$bare" || { echo "$me line $LINENO"; return 1; }
  begin 4 || { echo "$me: T4 didn't start while origin was away"; return 1; }
  check wait_for 20 unwrapped "$(term_of)" "main couldn" || { echo "$me: T4 wasn't told the fetch failed"; kanna read "$(term_of)"; return 1; }
  check unwrapped "$(term_of)" "carry on from what you have" || return 1
}

scenario merge_queue_origin_away M4
merge_queue_origin_away() {
  local me=merge_queue_origin_away repo bare other before dw
  origin_queue 2 || { echo "$me: no queue to test"; return 1; }
  before="$(git -C "$bare" rev-parse main)"
  origin_away
  origin_work 1 touch one.txt && origin_work 2 touch two.txt || { echo "$me line $LINENO"; return 1; }
  origin_merge 1 && check wait_for 90 origin_landed 1 || { echo "$me: T1 didn't land while origin was away"; origin_dump; return 1; }
  origin_merge 2 && check wait_for 90 origin_landed 2 || { echo "$me: T2 didn't land on T1 while origin was away"; origin_dump; return 1; }
  check test "$(git -C "$bare" rev-parse main)" == "$before" || return 1
  check wait_for 10 origin_queue_says "2 landings aren't on origin yet" || { echo "$me: the queue doesn't say what origin lacks"; origin_dump; return 1; }
  stop_daemon && start_daemon || { echo "$me line $LINENO"; return 1; }
  check wait_for 20 origin_queue_says "2 landings aren't on origin yet" || { echo "$me: a restart forgot what origin lacks"; origin_dump; return 1; }
  origin_tab || return 1
  check wait_for 20 origin_line "*Origin is away.*" && check test "$(origin_rows | grep -c 'landed as .* · not on origin yet')" == 2 || { echo "$me: the tab doesn't say origin is away: $(origin_desk queueOrigin), $(origin_rows)"; return 1; }
  origin_shot away
  origin_back
  origin_click '"queueRetry":true' || { echo "$me: the tab has no Try now"; return 1; }
  check wait_for 60 origin_settled || { echo "$me: the landings didn't reach origin once it was back"; origin_dump; return 1; }
  check origin_has one.txt && check origin_has two.txt || { echo "$me: origin's main lacks a landing"; return 1; }
  check wait_for 10 origin_line None && ! grep -q "not on origin" <<<"$(origin_rows)" || { echo "$me: the tab still says origin lacks something: $(origin_desk queueOrigin), $(origin_rows)"; return 1; }
}

scenario merge_queue_mains_apart M4
merge_queue_mains_apart() {
  local me=merge_queue_mains_apart repo bare other dw
  origin_queue 2 || { echo "$me: no queue to test"; return 1; }
  origin_away
  origin_work 1 touch one.txt && origin_merge 1 && check wait_for 90 origin_landed 1 || { echo "$me: T1 didn't land while origin was away"; origin_dump; return 1; }
  origin_theirs touch theirs.txt slow || { echo "$me line $LINENO"; return 1; }
  origin_tab || return 1
  origin_back
  (cd "$repo" && kanna queue retry) >/dev/null
  check wait_for 30 eval 'origin_line "*moved while it was away*" && grep -q "^Origin'"'"'s main: " <<<"$(origin_rows)"' || { echo "$me: the tab doesn't show the join: $(origin_desk queueOrigin), $(origin_rows)"; return 1; }
  ! origin_click '"queue":"'"$(origin_desk queue.0.id)"'","takeOut":true' || { echo "$me: the join can be taken out"; return 1; }
  origin_shot join
  check wait_for 90 origin_settled || { echo "$me: the two mains weren't joined"; origin_dump; return 1; }
  check origin_has one.txt && check origin_has theirs.txt || { echo "$me: the join lacks a side"; return 1; }
  grep -q "$(git -C "$bare" rev-parse main)" "$repo/.kanna-worktrees/merge-queue/.kanna/tmp/tested" || { echo "$me: the join wasn't tested"; return 1; }
  origin_away
  origin_work 2 sh -c 'echo ours >clash.txt' && origin_merge 2 && check wait_for 90 origin_landed 2 || { echo "$me: T2 didn't land while origin was away"; origin_dump; return 1; }
  origin_theirs sh -c 'echo theirs >clash.txt' || { echo "$me line $LINENO"; return 1; }
  origin_back
  (cd "$repo" && kanna queue retry) >/dev/null
  check wait_for 60 origin_queue_says "needs you.*conflict in clash.txt" || { echo "$me: the queue doesn't say the two mains conflict"; origin_dump; return 1; }
  check wait_for 10 origin_line "*Needs you: origin's main conflicts with what landed, in clash.txt.*" || { echo "$me: the tab doesn't say the two mains conflict: $(origin_desk queueOrigin)"; return 1; }
  origin_shot conflict
  (cd "$other" && git pull -q && git fetch -q "$repo" refs/kanna/stand-in && { git merge -q FETCH_HEAD >/dev/null 2>&1; echo both >clash.txt; git add -A && git commit -qm both && git push -q origin main; }) || { echo "$me line $LINENO"; return 1; }
  (cd "$repo" && kanna queue retry) >/dev/null
  check wait_for 60 origin_settled || { echo "$me: a merge pushed by hand didn't settle it"; origin_dump; return 1; }
  ! origin_queue_says "needs you" || { echo "$me: the queue still says it needs you"; origin_dump; return 1; }
}

scenario task_scripts M4
task_scripts() {
  start_daemon && start_app || { echo "task_scripts line $LINENO"; return 1; }
  local repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/local/repo" agent="$KANNA_STATE_DIR/agent"
  mkdir -p "$repo/.kanna" && git -C "$repo" init -q -b main || { echo "task_scripts line $LINENO"; return 1; }
  repo="$(cd "$repo" && pwd -P)"
  printf 'target\nmade-by-setup\n' >"$repo/.gitignore"
  cat >"$repo/.kanna/setup.sh" <<SETUP
#!/bin/sh
echo "\$KANNA_TASK" >>"$KANNA_STATE_DIR/setups"
env | grep '^KANNA_' | grep -v '^KANNA_TERMINAL\|^KANNA_SOCKET\|^KANNA_STATE' | sort >made-by-setup
[ "\$KANNA_TASK_NAME" = Fails ] && { echo broken; exit 3; }
echo set up
SETUP
  cat >"$repo/.kanna/teardown.sh" <<TEARDOWN
#!/bin/sh
env | grep '^KANNA_TASK=' >"$KANNA_STATE_DIR/torn"
echo tearing down here
[ -e "$KANNA_STATE_DIR/teardown-fails" ] && { echo broken; exit 2; }
exit 0
TEARDOWN
  chmod +x "$repo/.kanna/setup.sh" "$repo/.kanna/teardown.sh"
  printf '{"version": 1, "tasks": {"setup": ".kanna/setup.sh", "teardown": ".kanna/teardown.sh", "timeout": 30}}\n' >"$repo/.kanna/config.json"
  git -C "$repo" add -A && git -C "$repo" -c user.email=e@e -c user.name=e commit -q -m first || { echo "task_scripts line $LINENO"; return 1; }
  printf '#!/bin/sh\necho "agent sees: $(tr "\\n" " " <made-by-setup 2>/dev/null)"\nexec sleep 600\n' >"$agent" && chmod +x "$agent"
  in_repo() { (cd "$repo" && kanna "$@"); }
  in_repo task new "Sets up" "go" --agent "$agent" >/dev/null && in_repo task new "Fails" "go" --agent "$agent" >/dev/null && in_repo task new "Kept" "go" --agent "$agent" >/dev/null || { echo "task_scripts line $LINENO"; return 1; }
  local started wt p1; started="$(kanna task pick $(tid 1))" || { echo "task_scripts line $LINENO"; return 1; }
  [[ "$started" =~ ^"moved $(sid 1) to the Desk: term-"[0-9]+" in "([^ ]+)" (" ]] || { echo "task_scripts line $LINENO: $started"; return 1; }
  p1="Sets up" wt="${BASH_REMATCH[1]}"
  check wait_for 15 shows "$p1" "agent sees:" || { echo "task_scripts: the agent didn't start after setup"; kanna read "$p1"; return 1; }
  shows "$p1" "set up" || { echo "task_scripts: setup's output isn't in the agent's terminal"; kanna read "$p1"; return 1; }
  local base; base="$(git -C "$repo" rev-parse HEAD)"
  for want in "KANNA_TASK=$(sid 1)" "KANNA_TASK_NAME=Sets up" "KANNA_REPO=$repo" "KANNA_WORKTREE=$wt" "KANNA_BRANCH=${wt##*/}" "KANNA_BASE=$base"; do
    unwrapped "$p1" "$want" || { echo "task_scripts: the agent's first command didn't see setup's $want"; kanna read "$p1"; return 1; }
  done
  check test "$(cat "$(git -C "$wt" rev-parse --absolute-git-dir)/kanna-setup")" == 0 || { echo "task_scripts line $LINENO"; return 1; }
  kanna task stop "$p1" >/dev/null && kanna task start "$p1" >/dev/null || { echo "task_scripts line $LINENO"; return 1; }
  check wait_for 10 is "$p1" state running && sleep 1 || { echo "task_scripts line $LINENO"; return 1; }
  check test "$(cat "$KANNA_STATE_DIR/setups" | xargs)" == "$(tid 1)" || { echo "task_scripts: setup ran again on a restart: $(cat "$KANNA_STATE_DIR/setups" | xargs)"; return 1; }
  local tab; tab="$(kanna task setup "$p1")" || { echo "task_scripts line $LINENO"; return 1; }
  [[ "$tab" =~ " runs again in "(term-[0-9]+)" (a Setup tab)"$ ]] || { echo "task_scripts line $LINENO: $tab"; return 1; }
  tab="${BASH_REMATCH[1]}"
  check wait_for 10 eval '[[ "$(cat "$KANNA_STATE_DIR/setups" | xargs)" == "$(tid 1) $(tid 1)" ]]' || { echo "task_scripts: the Setup tab didn't run setup"; return 1; }
  local elsewhere="$KANNA_STATE_DIR/volume/builds"
  mkdir -p "$elsewhere" && echo built >"$elsewhere/kanna" && ln -s "$elsewhere" "$wt/target" || { echo "task_scripts line $LINENO"; return 1; }
  touch "$KANNA_STATE_DIR/teardown-fails"
  [[ "$(kanna task done "$p1")" == "$(sid 1)'s teardown runs in term-"*": "* ]] || { echo "task_scripts: done didn't say teardown runs in the agent's pane"; return 1; }
  check wait_for 10 shows "$p1" "teardown failed (exit 2)" || { echo "task_scripts: the agent's pane doesn't show the failed teardown"; kanna read "$p1"; return 1; }
  shows "$p1" "tearing down here" || { echo "task_scripts: teardown's output isn't in the agent's pane"; kanna read "$p1"; return 1; }
  kanna read "$tab" >/dev/null 2>&1 && { echo "task_scripts: the task's tabs weren't closed for teardown"; return 1; }
  check test -d "$wt" || { echo "task_scripts: a failed teardown removed the worktree"; return 1; }
  check wait_for 5 eval 'in_repo task list | placed | grep -qE "^$(sid 1) +Sets up +Desk +teardown failed \(exit 2\)"' || { echo "task_scripts: task list doesn't say teardown failed"; in_repo task list; return 1; }
  rm -f "$KANNA_STATE_DIR/teardown-fails" "$KANNA_STATE_DIR/torn"
  kanna task done "$p1" >/dev/null || { echo "task_scripts line $LINENO"; return 1; }
  check wait_for 10 eval '[[ ! -e "$wt" ]]' || { echo "task_scripts: the merged task's worktree wasn't removed"; kanna read "$p1"; raw '{"id":1,"cmd":"tasks","args":{"action":"events","task":"'"$(tid 1)"'"}}'; return 1; }
  check test "$(cat "$KANNA_STATE_DIR/torn")" == "KANNA_TASK=$(tid 1)" || { echo "task_scripts: teardown didn't run again on Done"; return 1; }
  kanna read "$p1" >/dev/null 2>&1 && { echo "task_scripts: the agent's pane stayed after teardown succeeded"; return 1; }
  check test "$(cat "$elsewhere/kanna")" == built || { echo "task_scripts: cleanup removed what target/ links to"; return 1; }
  git -C "$repo" rev-parse --verify --quiet "refs/heads/${wt##*/}" >/dev/null && { echo "task_scripts: the merged branch is left"; return 1; }
  raw '{"id":1,"cmd":"tasks","args":{"action":"events","task":"'"$(tid 1)"'"}}' | grep -q '"cleaned up"' || { echo "task_scripts: cleanup isn't in the first task's events"; return 1; }
  rm -f "$KANNA_STATE_DIR/torn"
  started="$(kanna task pick $(tid 2))" || { echo "task_scripts line $LINENO"; return 1; }
  [[ "$started" =~ ^"moved $(sid 2) to the Desk: term-"[0-9]+" in "([^ ]+)" (" ]] || { echo "task_scripts line $LINENO: $started"; return 1; }
  local p2="Fails" wt2="${BASH_REMATCH[1]}"
  check wait_for 15 is "$p2" state exited || { echo "task_scripts: a failed setup didn't stop the task"; kanna read "$p2"; return 1; }
  shows "$p2" "setup failed (exit 3)" || { echo "task_scripts: the terminal doesn't say setup failed"; kanna read "$p2"; return 1; }
  shows "$p2" "agent sees:" && { echo "task_scripts: the agent started after a failed setup"; return 1; }
  check wait_for 5 eval 'in_repo task list | placed | grep -qE "^$(sid 2) +Fails +Desk +setup failed \(exit 3\)"' || { echo "task_scripts: task list doesn't say setup failed"; in_repo task list; return 1; }
  raw '{"id":1,"cmd":"tasks","args":{"action":"events","task":"'"$(tid 2)"'"}}' | grep -q '"setup failed"' || { echo "task_scripts: the failure isn't in t2's events"; return 1; }
  kanna task start "$p2" >/dev/null || { echo "task_scripts line $LINENO"; return 1; }
  check wait_for 10 shows "$p2" "agent sees:" || { echo "task_scripts: start didn't start the agent anyway"; kanna read "$p2"; return 1; }
  in_repo task list | placed | grep -qE "^$(sid 2) +Fails +Desk +setup failed" && { echo "task_scripts: a task started anyway still says setup failed"; return 1; }
  [[ "$(kanna task setup "$p2")" == "$(sid 2)'s setup runs again in "*"(a Setup tab)" ]] || { echo "task_scripts: task setup didn't open a Setup tab"; return 1; }
  check wait_for 10 eval '[[ "$(cat "$KANNA_STATE_DIR/setups" | xargs)" == "$(tid 1) $(tid 1) $(tid 2) $(tid 2)" ]]' || { echo "task_scripts: task setup didn't run it again: $(cat "$KANNA_STATE_DIR/setups" | xargs)"; return 1; }
  echo work >"$wt2/work.txt" && git -C "$wt2" add work.txt && git -C "$wt2" -c user.email=e@e -c user.name=e commit -q -m work || { echo "task_scripts line $LINENO"; return 1; }
  kanna task done "$p2" >/dev/null || { echo "task_scripts line $LINENO"; return 1; }
  check wait_for 10 eval 'raw "{\"id\":1,\"cmd\":\"tasks\",\"args\":{\"action\":\"events\",\"task\":\"$(tid 2)\"}}" | grep -q "isn.t merged into main"' || { echo "task_scripts: an unmerged task wasn't kept, saying why"; raw '{"id":1,"cmd":"tasks","args":{"action":"events","task":"'"$(tid 2)"'"}}'; return 1; }
  check test "$(cat "$KANNA_STATE_DIR/torn")" == "KANNA_TASK=$(tid 2)" || { echo "task_scripts: teardown didn't run on t2's Done"; return 1; }
  check test -f "$wt2/work.txt" && git -C "$repo" rev-parse --verify --quiet "refs/heads/${wt2##*/}" >/dev/null || { echo "task_scripts: the unmerged worktree or branch went"; return 1; }
  rm -f "$KANNA_STATE_DIR/torn"
  started="$(kanna task pick $(tid 3))" || { echo "task_scripts line $LINENO"; return 1; }
  [[ "$started" =~ ^"moved $(sid 3) to the Desk: term-"[0-9]+" in "([^ ]+)" (" ]] || { echo "task_scripts line $LINENO: $started"; return 1; }
  local p3="Kept" wt3="${BASH_REMATCH[1]}"
  check wait_for 15 shows "$p3" "agent sees:" || { echo "task_scripts line $LINENO"; kanna read "$p3"; return 1; }
  [[ "$(kanna task done "$p3" --keep)" == "$(sid 3) is done: closed "* ]] || { echo "task_scripts: done --keep didn't end the task"; return 1; }
  check wait_for 10 eval 'raw "{\"id\":1,\"cmd\":\"tasks\",\"args\":{\"action\":\"events\",\"task\":\"$(tid 3)\"}}" | grep -q "kanna task done --keep"' || { echo "task_scripts: done --keep isn't in the task's events"; return 1; }
  check test ! -e "$KANNA_STATE_DIR/torn" && check test -d "$wt3" || { echo "task_scripts: done --keep ran teardown or removed the worktree"; return 1; }
}

scenario shelf_rename M4
shelf_rename() {
  local agent="$repo_root/tools/mock-agent/mock-agent" repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/local/repo"
  mkdir -p "$repo/.kanna" && git -C "$repo" init -q -b main && git -C "$repo" -c user.email=e@e -c user.name=e commit -q --allow-empty -m first || { echo "shelf_rename line $LINENO"; return 1; }
  printf '{"version": 1, "shelf": {"runners": 0}}\n' >"$repo/.kanna/config.json"
  repo="$(cd "$repo" && pwd -P)"
  start_daemon || { echo "shelf_rename line $LINENO"; return 1; }
  in_repo() { (cd "$repo" && kanna "$@"); }
  named() { raw '{"id":1,"cmd":"tasks","args":{"action":"list"}}' | python3 -c 'import json, sys; t = json.load(sys.stdin)["shelf"][0]; print(t["name"], "|", t["message"])'; }
  in_repo task new "Old name" "work 1" --agent "$agent" >/dev/null || { echo "shelf_rename line $LINENO"; return 1; }
  check test "$(in_repo task name $(tid 1) "New name")" == 'named '"$(sid 1)"' "New name"' || { echo "shelf_rename: task name on a Shelf task"; return 1; }
  check test "$(named)" == "New name | work 1" || { echo "shelf_rename: the entry kept its old name, or its first message changed"; named; return 1; }
  env -u KANNA_NO_INITIAL_WINDOW KANNA_START_DIR="$repo" "$app" --bg >>"$out/app.log" 2>&1 &
  app_pid=$!
  wait_for 10 app_attached || { echo "the app did not attach"; return 1; }
  desk() { raw '{"id":1,"cmd":"debug.desk","args":{"window":"d1"}}' | field "$1"; }
  check wait_for 10 eval '[[ "$(desk shelf)" == "[\"$(tid 1)\"]" ]]' || { desk shelf; return 1; }
  in_repo task pick $(tid 1) >/dev/null || { echo "shelf_rename line $LINENO"; return 1; }
  check wait_for 10 eval '[[ "$(desk tasks.0.title)" == "New name" ]]' || { echo "shelf_rename: the Shelf doesn't show the new name"; desk tasks; return 1; }
  kanna workspace list --all --json | python3 -c 'import json, sys; sys.exit(not any(p.get("name") == "New name" for p in json.load(sys.stdin)["panes"]))' || { echo "shelf_rename: the started task's pane isn't named from its entry"; kanna workspace list --all; return 1; }
}
