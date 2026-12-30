machine_vm() {
  machine_paired_vm "$1" || return 1
  start_app || { echo "$1 line $LINENO"; return 1; }
  machines() { raw '{"id":1,"cmd":"debug.machines"}' | field "$1"; }
  check wait_for 20 eval '[[ "$(machines links.0.attached)" == True ]]' || { echo "$1: the app didn't link to vm"; raw '{"id":1,"cmd":"debug.machines"}'; return 1; }
  check test "$(machines links.0.machine) $(machines links.0.daemon.machine) $(machines links.0.path.path)" == "vm vm direct" || { raw '{"id":1,"cmd":"debug.machines"}'; return 1; }
}

scenario machine_two_apps M4
machine_two_apps() {
  local vm vm_pid vm_app
  machine_vm machine_two_apps || return 1
  KANNA_SOCKET="$vm/kanna.sock" KANNA_STATE_DIR="$vm/state" "$app" --bg >>"$out/app-vm.log" 2>&1 &
  vm_app=$!
  vapp() { vraw '{"id":1,"cmd":"debug.app"}' | field "$1"; }
  check wait_for 20 eval '[[ "$(vapp pid)" == "$vm_app" ]]' || { echo "machine_two_apps: vm's own app didn't attach beside this Mac's"; vraw '{"id":1,"cmd":"debug.app"}'; return 1; }
  check test "$(machines links.0.attached)" == True || { echo "machine_two_apps: vm's own app took this Mac's link"; raw '{"id":1,"cmd":"debug.machines"}'; return 1; }

  local toasts='import json, sys; print(" ".join(t["title"] for t in json.load(sys.stdin)["toasts"]))'
  vraw '{"id":1,"cmd":"debug.type","args":{"focused":true,"text":""}}' >/dev/null
  vmk toast "from vm" >/dev/null || { echo "machine_two_apps line $LINENO"; return 1; }
  check wait_for 5 eval '[[ "$(vraw "{\"id\":1,\"cmd\":\"debug.toasts\"}" | python3 -c "$toasts")" == "from vm" ]]' || { echo "machine_two_apps: kanna toast on vm didn't reach vm's app"; return 1; }
  check test -z "$(raw '{"id":1,"cmd":"debug.toasts"}' | python3 -c "$toasts")" || { echo "machine_two_apps: kanna toast on vm reached this Mac's app"; return 1; }

  local opened term window
  opened="$(vmk open --window new --json)" || { echo "machine_two_apps: $opened"; return 1; }
  term="$(echo "$opened" | field pane.id)" window="$(echo "$opened" | field window)"
  local focused; focused="$(vmk focus "$term" --json | field front)"
  [[ "$focused" == "$window" ]] || { echo "machine_two_apps: a focus on vm wasn't brought forward by vm's app: $focused"; return 1; }
  local repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/team/shared"
  mkdir -p "$repo" && git -C "$repo" init -q -b main && git -C "$repo" -c user.email=e@e -c user.name=e commit -q --allow-empty -m first && git -C "$repo" remote add origin https://example.com/team/shared.git || { echo "machine_two_apps line $LINENO"; return 1; }
  repo="$(cd "$repo" && pwd -P)"
  local desk; desk="$(cd / && vmk "$repo")" && [[ "$desk" == "opened d"* ]] || { echo "machine_two_apps: kanna PATH on vm: $desk"; return 1; }
  desk="${desk#opened }" desk="${desk%% *}"
  check wait_for 5 eval '[[ "$(vraw "{\"id\":1,\"cmd\":\"debug.desk\",\"args\":{\"window\":\"$desk\"}}" | field ok)" == True ]]' || { echo "machine_two_apps: kanna PATH on vm said $desk but vm's app has no such Desk"; vraw "{\"id\":1,\"cmd\":\"debug.desk\",\"args\":{\"window\":\"$desk\"}}"; vraw '{"id":1,"cmd":"debug.app"}'; return 1; }
  local there; there="$(raw "{\"id\":1,\"cmd\":\"debug.desk\",\"args\":{\"window\":\"$desk\"}}")"
  [[ "$(echo "$there" | field ok)" == False ]] || { echo "machine_two_apps: kanna PATH on vm opened a Desk in this Mac's app: $there"; return 1; }
  vterm() { KANNA_SOCKET="$vm/kanna.sock" terminal grid.0 "{\"pane\":\"$term\"}"; }
  mterm() { terminal grid.0 "{\"pane\":\"$term@vm\"}"; }
  check wait_for 10 eval '[[ "$(mterm 2>/dev/null)" =~ ^[0-9]+$ && "$(vterm 2>/dev/null)" =~ ^[0-9]+$ ]]' || { echo "machine_two_apps: both apps don't show vm's terminal"; return 1; }
  vraw "{\"id\":1,\"cmd\":\"debug.desk\",\"args\":{\"window\":\"$window\",\"size\":[1100,700]}}" >/dev/null
  raw "{\"id\":1,\"cmd\":\"debug.desk\",\"args\":{\"window\":\"$window@vm\",\"size\":[600,400]}}" >/dev/null

  vtype() { vraw "{\"id\":1,\"cmd\":\"debug.type\",\"args\":{\"pane\":\"$term\",\"text\":\"$1\"}}" >/dev/null; }
  mtype() { raw "{\"id\":1,\"cmd\":\"debug.type\",\"args\":{\"pane\":\"$term@vm\",\"text\":\"$1\"}}" >/dev/null; }
  sizes() { [[ "$(vterm) $(mterm)" == "$1 $1" ]]; }
  vtype 'echo from-vm-app\n'
  check wait_for 5 eval '[[ "$(vmk read "$term")" == *"from-vm-app"$'"'"'\n'"'"'*"from-vm-app"* ]]' || { echo "machine_two_apps: vm's app didn't type"; vmk read "$term"; return 1; }
  local wide narrow
  check wait_for 5 eval '[[ "$(vterm)" == "$(mterm)" ]]' || { echo "machine_two_apps: the apps draw different sizes after vm's app typed: $(vterm) $(mterm)"; return 1; }
  wide="$(vterm)"
  mtype 'echo from-mac-app\n'
  check wait_for 5 eval '[[ "$(vmk read "$term")" == *"from-mac-app"$'"'"'\n'"'"'*"from-mac-app"* ]]' || { echo "machine_two_apps: this Mac's app didn't type"; vmk read "$term"; return 1; }
  check wait_for 5 eval '[[ "$(mterm)" -lt "$wide" ]]' || { echo "machine_two_apps: the size didn't follow this Mac's app: $(mterm) of $wide"; return 1; }
  check wait_for 5 eval '[[ "$(vterm)" == "$(mterm)" ]]' || { echo "machine_two_apps: vm's app doesn't draw this Mac's size: $(vterm) $(mterm)"; return 1; }
  narrow="$(mterm)"
  mtype 'stty size\n'
  check wait_for 5 eval '[[ "$(vmk read "$term")" == *" $narrow"$'"'"'\n'"'"'* ]]' || { echo "machine_two_apps: the pty isn't $narrow wide"; vmk read "$term"; return 1; }
  vraw "{\"id\":1,\"cmd\":\"debug.terminal\",\"args\":{\"pane\":\"$term\",\"scroll\":1}}" >/dev/null
  check wait_for 5 sizes "$wide" || { echo "machine_two_apps: scrolling in vm's app didn't take the size: $(vterm) $(mterm)"; return 1; }
  raw "{\"id\":1,\"cmd\":\"debug.terminal\",\"args\":{\"pane\":\"$term@vm\",\"scroll\":1}}" >/dev/null
  check wait_for 5 sizes "$narrow" || { echo "machine_two_apps: scrolling in this Mac's app didn't take the size: $(vterm) $(mterm)"; return 1; }
  vtype ':\n'
  check wait_for 5 sizes "$wide" || { echo "machine_two_apps: typing in vm's app didn't take the size back: $(vterm) $(mterm)"; return 1; }

  stop_pid "$vm_app"
  check wait_for 5 eval '[[ "$(vraw "{\"id\":1,\"cmd\":\"debug.app\"}" | field error.code)" == no_app ]]' || { echo "machine_two_apps: a request from vm reached this Mac's app"; vraw '{"id":1,"cmd":"debug.app"}'; return 1; }
  check test "$(machines links.0.attached)" == True || { echo "machine_two_apps: this Mac's link went with vm's app"; return 1; }
  focused="$(vmk focus "$term" --json | field front)"
  [[ "$focused" == None ]] || { echo "machine_two_apps: with vm's app gone, a focus on a window of no task went to this Mac's app: $focused"; return 1; }
  check wait_for 5 eval '[[ "$(mterm)" == "$narrow" ]]' || { echo "machine_two_apps: this Mac's app didn't get the size when vm's went: $(mterm)"; return 1; }
  mtype 'echo after-vm-app\n'
  check wait_for 5 eval '[[ "$(vmk read "$term")" == *"after-vm-app"$'"'"'\n'"'"'*"after-vm-app"* ]]' || { echo "machine_two_apps: this Mac's app stopped typing"; return 1; }
}

one_desk() {
  machine_vm "$1" || return 1
  KANNA_SOCKET="$vm/kanna.sock" KANNA_STATE_DIR="$vm/state" "$app" --bg >>"$out/app-vm.log" 2>&1 &
  vm_app=$!
  check wait_for 20 eval '[[ "$(vraw "{\"id\":1,\"cmd\":\"debug.app\"}" | field pid)" == "$vm_app" ]]' || { echo "$1: vm's app didn't attach"; return 1; }
  check wait_for 20 eval '[[ "$(vraw "{\"id\":1,\"cmd\":\"debug.machines\"}" | field links.0.attached)" == True ]]' || { echo "$1: vm's app didn't link to mbp"; vraw '{"id":1,"cmd":"debug.machines"}'; return 1; }
  repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/team/shared"
  mkdir -p "$repo" && git -C "$repo" init -q -b main && git -C "$repo" -c user.email=e@e -c user.name=e commit -q --allow-empty -m first && git -C "$repo" remote add origin https://example.com/team/shared.git || { echo "$1 line $LINENO"; return 1; }
  repo="$(cd "$repo" && pwd -P)"
  local opened
  opened="$(cd / && kanna "$repo")" && [[ "$opened" =~ (d[0-9]+) ]] && md="${BASH_REMATCH[1]}" || { echo "$1: kanna PATH on mbp: $opened"; return 1; }
  opened="$(cd / && vmk "$repo")" && [[ "$opened" =~ (d[0-9]+) ]] && vd="${BASH_REMATCH[1]}" || { echo "$1: kanna PATH on vm: $opened"; return 1; }
  mdesk() { raw "{\"id\":1,\"cmd\":\"debug.desk\",\"args\":{\"window\":\"$md\"}}" | field "$1"; }
  vdesk() { vraw "{\"id\":1,\"cmd\":\"debug.desk\",\"args\":{\"window\":\"$vd\"}}" | field "$1"; }
  a="$(cd "$repo" && kanna --json task new "Mac work" "hello" | field task.id)" && b="$(cd "$repo" && vmk --json task new "Vm work" "hello" | field task.id)" || { echo "$1 line $LINENO"; return 1; }
  check wait_for 20 eval '[[ "$(mdesk shelf)" == "[\"$a\", \"$b@vm\"]" && "$(vdesk shelf)" == "[\"$a@mbp\", \"$b\"]" ]]' || { echo "$1: the two Shelves"; mdesk shelf; vdesk shelf; return 1; }
}
one_desk_picked() {
  one_desk "$1" || return 1
  raw "{\"id\":1,\"cmd\":\"debug.click\",\"args\":{\"shelf\":\"$a\",\"window\":\"$md\"}}" >/dev/null
  raw "{\"id\":1,\"cmd\":\"debug.click\",\"args\":{\"shelf\":\"$b@vm\",\"window\":\"$md\"}}" >/dev/null
  check wait_for 20 eval '[[ "$(mdesk rows.0.task) $(mdesk rows.1.task)" =~ ^term-[0-9]+\ term-[0-9]+@vm$ && "$(vdesk rows.0.task) $(vdesk rows.1.task)" =~ ^term-[0-9]+@mbp\ term-[0-9]+$ ]]' || { echo "$1: two picks on mbp didn't put both tasks on both Desks"; mdesk rows; vdesk rows; mdesk note; return 1; }
  ap="$(mdesk rows.0.task)" bp="$(vdesk rows.1.task)"
  check wait_for 20 eval '[[ "$(mdesk tasks.0.status)$(mdesk tasks.1.status)$(vdesk tasks.0.status)$(vdesk tasks.1.status)" == idleidleidleidle ]]' || { echo "$1: the agents aren't idle on both"; mdesk tasks; vdesk tasks; return 1; }
}
one_desk_rows() { python3 -c 'import json, sys; print([(r["task"].split("@")[0], r["sub"]) for r in json.load(sys.stdin)])'; }

scenario one_desk_alike M4
one_desk_alike() {
  local vm vm_pid vm_app repo md vd a b ap bp
  one_desk_picked one_desk_alike || return 1
  check wait_for 10 eval '[[ "$(mdesk times | one_desk_rows)" == "$(vdesk times | one_desk_rows)" ]]' || { echo "one_desk_alike: the Desk views differ"; mdesk times; vdesk times; return 1; }
  [[ "$(mdesk times.0.sub)" == "idle "*"m · on mbp · mock-agent · $a" && "$(mdesk times.1.sub)" == "idle "*"m · on vm · mock-agent · $b" ]] || { echo "one_desk_alike: the rows"; mdesk times; return 1; }
  check test "$(mdesk tally) $(vdesk tally) $(mdesk over)" == "2 of 3 tasks 2 of 3 tasks False" || { echo "one_desk_alike: the counts"; mdesk tally; vdesk tally; return 1; }
  sleep 0.5; snap "$md" one_desk_alike >/dev/null
  raw "{\"id\":1,\"cmd\":\"debug.click\",\"args\":{\"task\":\"$bp@vm\",\"window\":\"$md\"}}" >/dev/null
  vraw "{\"id\":1,\"cmd\":\"debug.click\",\"args\":{\"task\":\"$ap@mbp\",\"window\":\"$vd\"}}" >/dev/null
  check wait_for 10 eval '[[ "$(mdesk window.dock.pane) $(vdesk window.dock.pane)" == "$bp@vm $ap@mbp" ]]' || { echo "one_desk_alike: each app doesn't have its own active task"; mdesk window.dock; vdesk window.dock; return 1; }
  check test "$(mdesk header) | $(vdesk header)" == "$b · vm | $a · mbp" || { echo "one_desk_alike: the headers"; mdesk header; vdesk header; return 1; }
  sleep 0.5; snap "$md" one_desk_alike-active >/dev/null
  raw "{\"id\":1,\"cmd\":\"debug.click\",\"args\":{\"deskView\":\"$md\"}}" >/dev/null
  check wait_for 10 eval '[[ "$(mdesk active)" == "$bp@vm" && "$(mdesk page)" == True ]]' || { echo "one_desk_alike: the Desk view on mbp"; mdesk active; return 1; }
  check test "$(vdesk window.dock.pane)" == "$ap@mbp" || { echo "one_desk_alike: parking on mbp changed vm's app"; return 1; }
  check wait_for 10 eval '[[ "$(mdesk times | one_desk_rows)" == "$(vdesk times | one_desk_rows)" ]]' || { echo "one_desk_alike: a task active on one Mac changed its idle time there"; mdesk times; vdesk times; return 1; }
}

scenario one_desk_routing M4
one_desk_routing() {
  local vm vm_pid vm_app repo md vd a b ap bp
  one_desk_picked one_desk_routing || return 1
  shown() { echo "$(mdesk window.dock.pane)|$(mdesk page) $(vdesk window.dock.pane)|$(vdesk page)"; }
  vraw "{\"id\":1,\"cmd\":\"debug.click\",\"args\":{\"task\":\"$ap@mbp\",\"window\":\"$vd\"}}" >/dev/null
  check wait_for 10 eval '[[ "$(vdesk window.dock.pane) $(mdesk page)" == "$ap@mbp True" ]]' || { echo "one_desk_routing: vm's app doesn't show mbp's task while mbp's shows its Desk view"; shown; return 1; }
  sleep 1.5
  kanna task activate "$a" >/dev/null || { echo "one_desk_routing line $LINENO"; return 1; }
  check wait_for 10 eval '[[ "$(mdesk window.dock.pane) $(vdesk window.dock.pane)" == "$ap $ap@mbp" && "$(mdesk page) $(vdesk page)" != *True* ]]' || { echo "one_desk_routing: activating on mbp what vm shows didn't show it on mbp"; shown; return 1; }
  vraw '{"id":1,"cmd":"debug.type","args":{"focused":true,"text":" "}}' >/dev/null; sleep 1.5
  kanna task park "$a" >/dev/null || { echo "one_desk_routing line $LINENO"; return 1; }
  check wait_for 10 eval '[[ "$(mdesk page)" == True ]]' || { echo "one_desk_routing: parking on mbp didn't show its Desk view"; shown; return 1; }
  check test "$(vdesk window.dock.pane) $(vdesk page)" == "$ap@mbp False" || { echo "one_desk_routing: parking on mbp changed vm's app"; shown; return 1; }
}

scenario one_desk_same_task M4
one_desk_same_task() {
  local vm vm_pid vm_app repo md vd a b ap bp
  one_desk_picked one_desk_same_task || return 1
  raw "{\"id\":1,\"cmd\":\"debug.click\",\"args\":{\"task\":\"$bp@vm\",\"window\":\"$md\"}}" >/dev/null
  vraw "{\"id\":1,\"cmd\":\"debug.click\",\"args\":{\"task\":\"$bp\",\"window\":\"$vd\"}}" >/dev/null
  check wait_for 10 eval '[[ "$(mdesk window.dock.pane) $(vdesk window.dock.pane)" == "$bp@vm $bp" ]]' || { echo "one_desk_same_task: both apps don't show vm's task"; mdesk window.dock; vdesk window.dock; return 1; }
  KANNA_TERMINAL="$bp" vmk open --name one --tab >/dev/null && KANNA_TERMINAL="$bp" vmk open --name two --tab >/dev/null || { echo "one_desk_same_task line $LINENO"; return 1; }
  local tabs='import json, sys; print(" ".join(t["id"].split("@")[0] for t in json.load(sys.stdin)))'
  check wait_for 10 eval '[[ "$(mdesk window.tabs | python3 -c "$tabs")" == "$(vdesk window.tabs | python3 -c "$tabs")" && "$(vdesk window.tabs.1.id)" == tab-* ]]' || { echo "one_desk_same_task: the tabs differ"; mdesk window.tabs; vdesk window.tabs; return 1; }
  local first; first="$(vdesk window.tabs.0.id)"
  check wait_for 5 eval '[[ "$(mdesk window.tab)" == "$(vdesk window.tab)@vm" && "$(vdesk window.tab)" != "$first" ]]' || { echo "one_desk_same_task: the shown tab differs"; mdesk window.tab; vdesk window.tab; return 1; }
  raw "{\"id\":1,\"cmd\":\"debug.click\",\"args\":{\"tab\":\"$first@vm\"}}" >/dev/null
  check wait_for 5 eval '[[ "$(mdesk window.tab) $(vdesk window.tab)" == "$first@vm $first" ]]' || { echo "one_desk_same_task: changing tab on mbp didn't change it on vm"; mdesk window.tab; vdesk window.tab; return 1; }
}

scenario one_desk_shelved_elsewhere M4
one_desk_shelved_elsewhere() {
  local vm vm_pid vm_app repo md vd a b ap bp
  one_desk_picked one_desk_shelved_elsewhere || return 1
  vraw "{\"id\":1,\"cmd\":\"debug.click\",\"args\":{\"task\":\"$bp\",\"window\":\"$vd\"}}" >/dev/null
  check wait_for 10 eval '[[ "$(vdesk window.dock.pane)" == "$bp" ]]' || { echo "one_desk_shelved_elsewhere: vm's app doesn't show its task"; return 1; }
  raw "{\"id\":1,\"cmd\":\"debug.click\",\"args\":{\"task\":\"$bp@vm\",\"window\":\"$md\",\"drop\":\"shelf\"}}" >/dev/null
  check wait_for 10 eval '[[ "$(vdesk page) $(vdesk active)" == "True None" && "$(vdesk note)" == "“Vm work” was moved to the Shelf on mbp." ]]' || { echo "one_desk_shelved_elsewhere: vm's app didn't go to its Desk view with the note"; vdesk page; vdesk active; vdesk note; return 1; }
  sleep 0.5; KANNA_SOCKET="$vm/kanna.sock" snap "$vd" one_desk_shelved >/dev/null
  check test "$(mdesk note)|$(mdesk shelf)|$(vdesk shelf)" == "|[\"$b@vm\"]|[\"$b\"]" || { echo "one_desk_shelved_elsewhere: the Shelves, and no note where it was done"; mdesk note; mdesk shelf; vdesk shelf; return 1; }
  vraw "{\"id\":1,\"cmd\":\"debug.click\",\"args\":{\"task\":\"$ap@mbp\",\"window\":\"$vd\"}}" >/dev/null
  raw "{\"id\":1,\"cmd\":\"debug.click\",\"args\":{\"task\":\"$ap\",\"window\":\"$md\"}}" >/dev/null
  check wait_for 10 eval '[[ "$(mdesk window.dock.pane) $(vdesk window.dock.pane)" == "$ap $ap@mbp" ]]' || { echo "one_desk_shelved_elsewhere: both apps don't show mbp's task"; return 1; }
  kanna task done "$a" >/dev/null || { echo "one_desk_shelved_elsewhere line $LINENO"; return 1; }
  check wait_for 10 eval '[[ "$(vdesk page) $(vdesk note)" == "True “Mac work” was marked done on mbp." ]]' || { echo "one_desk_shelved_elsewhere: vm's app doesn't say the task was done"; vdesk page; vdesk note; return 1; }
  check wait_for 10 eval '[[ "$(mdesk page) $(mdesk note)" == "True " ]]' || { echo "one_desk_shelved_elsewhere: mbp's app notes its own change"; mdesk page; mdesk note; return 1; }
}

scenario one_desk_away M4
one_desk_away() {
  local vm vm_pid vm_app repo md vd a b ap bp
  one_desk_picked one_desk_away || return 1
  local c; c="$(cd "$repo" && vmk --json task new "Later" "hello far needle" | field task.id)" || { echo "one_desk_away line $LINENO"; return 1; }
  check wait_for 20 eval '[[ "$(mdesk shelf)" == "[\"$c@vm\"]" ]]' || { echo "one_desk_away: vm's new task isn't on mbp's Shelf"; mdesk shelf; return 1; }
  key cmd+f; raw '{"id":1,"cmd":"debug.type","args":{"focused":true,"text":"needle"}}' >/dev/null
  check wait_for 5 eval '[[ "$(mdesk search.query) $(mdesk search.found)" == "needle [\"$c@vm\"]" ]]' || { echo "one_desk_away: a search on mbp doesn't find vm's task by its first message"; mdesk search; return 1; }
  key escape; key escape
  stop_pid "$vm_app"; kill "$vm_pid"
  check wait_for 20 eval '[[ "$(mdesk times.1.sub)" =~ ^offline\ since\ [0-9]{2}:[0-9]{2}\ ·\ was\ idle\ ·\ on\ vm$ ]]' || { echo "one_desk_away: an away task's row"; mdesk times; return 1; }
  sleep 0.5; snap "$md" one_desk_away-shelf >/dev/null
  raw "{\"id\":1,\"cmd\":\"debug.click\",\"args\":{\"shelf\":\"$c@vm\",\"window\":\"$md\"}}" >/dev/null
  check wait_for 10 eval '[[ "$(mdesk tally) $(mdesk note)" == "3 of 3 tasks “Later” starts when vm is back." ]]' || { echo "one_desk_away: a pick while vm is away"; mdesk tally; mdesk note; return 1; }
  [[ "$(mdesk times.2.sub)" == "offline since "*" · was stopped · on vm" ]] || { echo "one_desk_away: the picked row"; mdesk times; return 1; }
  sleep 0.5; snap "$md" one_desk_away >/dev/null
  raw "{\"id\":1,\"cmd\":\"debug.click\",\"args\":{\"task\":\"$bp@vm\",\"window\":\"$md\"}}" >/dev/null
  check wait_for 5 eval '[[ "$(mdesk window.dock.pane)" == "$bp@vm" && "$(mdesk header)" == "$b · vm  offline since "* ]]' || { echo "one_desk_away: an away task doesn't open"; mdesk window.dock; mdesk header; return 1; }
  sleep 0.5; snap "$md" one_desk_away-active >/dev/null
  KANNA_MACHINE_PORT="$(head -1 "$KANNA_STATE_DIR/offer" | field port)" KANNA_SOCKET="$vm/kanna.sock" KANNA_STATE_DIR="$vm/state" KANNA_KEEPER="$bin/kanna-keeper" "$bin/kanna-daemon" >>"$out/daemon-vm.log" 2>&1 &
  vm_pid=$!
  check wait_for 40 eval '[[ "$(vmk task list --all --json | python3 -c "import json, sys; print([(t[\"name\"], t[\"status\"]) for t in json.load(sys.stdin)[\"tasks\"]])")" == *"('"'"'Later'"'"', '"'"'idle'"'"')"* && "$(mdesk header)" == "$b · vm" ]]' || { echo "one_desk_away: the pick didn't start on vm when it was back"; vmk task list --all; mdesk header; return 1; }
}

scenario one_desk_toast M4
one_desk_toast() {
  local vm vm_pid vm_app repo md vd a b ap bp
  one_desk_picked one_desk_toast || return 1
  local titles='import json, sys; print(" ".join(t["title"] for t in json.load(sys.stdin)["toasts"] if t["title"].startswith("to-")))'
  mtoasts() { raw '{"id":1,"cmd":"debug.toasts"}' | python3 -c "$titles"; }
  vtoasts() { vraw '{"id":1,"cmd":"debug.toasts"}' | python3 -c "$titles"; }
  vraw '{"id":1,"cmd":"debug.type","args":{"focused":true,"text":" "}}' >/dev/null; sleep 1.5
  raw '{"id":1,"cmd":"debug.type","args":{"focused":true,"text":" "}}' >/dev/null; sleep 1.5
  KANNA_TERMINAL="$bp" vmk toast "to-mbp" >/dev/null || { echo "one_desk_toast line $LINENO"; return 1; }
  check wait_for 5 eval '[[ "$(mtoasts)|$(vtoasts)" == "to-mbp|" ]]' || { echo "one_desk_toast: a toast from vm's task didn't go to mbp, used last"; mtoasts; vtoasts; return 1; }
  vraw '{"id":1,"cmd":"debug.type","args":{"focused":true,"text":" "}}' >/dev/null; sleep 1.5
  KANNA_TERMINAL="$ap" kanna toast "to-vm" >/dev/null || { echo "one_desk_toast line $LINENO"; return 1; }
  check wait_for 5 eval '[[ "$(mtoasts)|$(vtoasts)" == "to-mbp|to-vm" ]]' || { echo "one_desk_toast: a toast from mbp's task didn't go to vm, used last"; mtoasts; vtoasts; return 1; }
  stop_pid "$vm_app"
  check wait_for 5 eval '[[ "$(vraw "{\"id\":1,\"cmd\":\"debug.app\"}" | field error.code)" == no_app ]]' || { echo "one_desk_toast: vm's app is still attached"; return 1; }
  KANNA_TERMINAL="$bp" vmk toast "to-mbp-alone" >/dev/null || { echo "one_desk_toast line $LINENO"; return 1; }
  check wait_for 5 eval '[[ "$(mtoasts)" == *to-mbp-alone* ]]' || { echo "one_desk_toast: with vm's app gone, a toast from vm's task didn't go to mbp"; mtoasts; return 1; }
}

scenario one_desk_retry M4
one_desk_retry() {
  local vm vm_pid vm_app repo md vd a b
  one_desk one_desk_retry || return 1
  local taken="$repo/.kanna-worktrees/$b"
  mkdir -p "$repo/.kanna-worktrees" && echo "in the way" >"$taken" || { echo "one_desk_retry line $LINENO"; return 1; }
  raw "{\"id\":1,\"cmd\":\"debug.click\",\"args\":{\"shelf\":\"$b@vm\",\"window\":\"$md\"}}" >/dev/null
  check wait_for 20 eval '[[ "$(mdesk times.0.sub)" == "stopped · couldn'"'"'t make "* ]]' || { echo "one_desk_retry: the row doesn't say why it didn't start"; mdesk times; return 1; }
  rm "$taken"
  raw "{\"id\":1,\"cmd\":\"debug.click\",\"args\":{\"task\":\"$b@vm\",\"window\":\"$md\"}}" >/dev/null
  check wait_for 20 eval '[[ "$(mdesk rows.0.task)" =~ ^term-[0-9]+@vm$ && "$(mdesk tasks.0.status)" == idle ]]' || { echo "one_desk_retry: a click on its row didn't start it on vm"; mdesk times; mdesk note; return 1; }
}

scenario one_desk_removed M4
one_desk_removed() {
  local vm vm_pid vm_app repo md vd a b ap bp
  one_desk_picked one_desk_removed || return 1
  check test "$(mdesk tally)" == "2 of 3 tasks" || { echo "one_desk_removed: the count before"; mdesk tally; return 1; }
  sleep 4
  kanna machine revoke vm >/dev/null || { echo "one_desk_removed line $LINENO"; return 1; }
  check wait_for 10 eval '[[ "$(mdesk tally)" == "1 of 3 tasks" && "$(mdesk times.0.task)" == "$ap" && "$(mdesk times.1.task)" != *@vm ]]' || { echo "one_desk_removed: vm's task is still on mbp's Desk"; mdesk tally; mdesk times; return 1; }
}

scenario builds_tab M4
builds_tab() {
  local repo; repo="$(e2e_repo builds)" || { echo "builds_tab line $LINENO"; return 1; }
  mkdir -p "$KANNA_STATE_DIR/guests"
  cat >"$KANNA_STATE_DIR/guests/queue.json" <<'JSON'
{"jobs":[{"job":"b-queued-one","machine":"linux","repo":"app","task":"t1","label":"Login screen","command":"xcodebuild build","stage":"queued","submitted":1},
{"job":"b-queued-two","machine":"linux","repo":"app","task":"t2","label":"Settings page","command":"swift test","stage":"queued","submitted":2}],
"recent":[{"job":"b-done","machine":"linux","label":"Widgets","command":"xcodebuild test","status":{"phase":"exited","code":65},"finished":1}]}
JSON
  start_daemon && start_app || { echo "builds_tab line $LINENO"; return 1; }
  desk() { raw "{\"id\":1,\"cmd\":\"debug.desk\",\"args\":{\"window\":\"$2\"}}" | field "$1"; }
  local opened d; opened="$(cd / && kanna "$repo")" && [[ "$opened" =~ ^opened\ (d[0-9]+) ]] || { echo "builds_tab line $LINENO: $opened"; return 1; }
  d="${BASH_REMATCH[1]}"
  raw "{\"id\":1,\"cmd\":\"debug.click\",\"args\":{\"page\":\"Builds\",\"window\":\"$d\"}}" >/dev/null
  check wait_for 10 eval '[[ "$(desk buildsPage "$d")" == True && "$(desk builds.0.rows.1.state "$d")" == "Queued · 2nd" ]]' || { echo "builds_tab: the page"; desk builds "$d"; return 1; }
  check test "$(desk builds.0.rows.0.label "$d") $(desk builds.0.recent.0.state "$d")" == "Login screen Failed · exit 65" || { desk builds "$d"; return 1; }
  sleep 0.5; snap "$d" builds_tab >/dev/null
  check test "$(kanna builds cancel b-queued-one)" == "taken out of the queue" || return 1
  check wait_for 5 eval '[[ "$(desk builds.0.rows.0.label "$d") $(desk builds.0.rows.0.state "$d")" == "Settings page Queued · 1st" ]]' || { echo "builds_tab: cancelling didn't reach the page"; desk builds "$d"; return 1; }
  check test "$(desk builds.0.recent.0.state "$d")" == "Cancelled" || { desk builds "$d"; return 1; }
}

scenario machine_ios_pane M4
machine_ios_pane() {
  local vm vm_pid
  machine_vm machine_ios_pane || return 1
  xcrun simctl list devices available 2>/dev/null | grep -q iPhone || { echo "machine_ios_pane: no iPhone simulator here; skipped"; kill "$vm_pid"; return 0; }
  local fake="$vm/Fake.app"
  mkdir -p "$fake/Sub" && echo binary >"$fake/Fake" && chmod +x "$fake/Fake" && ln -s Fake "$fake/Sub/Link"
  cat >"$fake/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict><key>CFBundleIdentifier</key><string>dev.kanna.e2e.fake</string><key>CFBundleExecutable</key><string>Fake</string><key>MinimumOSVersion</key><string>99.0</string><key>DTPlatformName</key><string>iphonesimulator</string></dict></plist>
PLIST
  fake="$(cd "$fake" && pwd -P)"
  state() { KANNA_SOCKET="$vm/kanna.sock" pane "$1" "$2"; }
  vmk open --window new ios --name no --app com.apple.Preferences --no-wait >/dev/null || { echo "machine_ios_pane line $LINENO"; return 1; }
  check wait_for 10 eval '[[ "$(state no error)" == *"runs a .app"* ]]' || { echo "machine_ios_pane: a bundle ID from vm wasn't refused"; state no error; return 1; }
  local opened id
  opened="$(vmk open --window new ios --name yes --app "$fake" --no-wait --json)" || { echo "machine_ios_pane line $LINENO"; return 1; }
  id="$(echo "$opened" | field pane.id)@vm"
  ask() { raw "{\"id\":1,\"cmd\":\"debug.ios\",\"args\":{\"pane\":\"$id\",\"approve\":$1}}" | field answered; }
  check wait_for 10 eval '[[ "$(ask false)" == True ]]' || { echo "machine_ios_pane: the pane didn't ask"; return 1; }
  check wait_for 5 eval '[[ "$(state yes error)" == *"declined on this Mac"* ]]' || { echo "machine_ios_pane: declining"; state yes error; return 1; }
  check test ! -e "$KANNA_STATE_DIR/ios-apps" || { echo "machine_ios_pane: a declined app was fetched"; return 1; }
  vmk restart yes >/dev/null 2>&1 &
  local restarting=$!
  check wait_for 10 eval '[[ "$(ask true)" == True ]]' || { echo "machine_ios_pane: restarting didn't ask again"; return 1; }
  check wait_for 20 eval '[[ "$(state yes error)" == *"needs iOS 99.0"* ]]' || { echo "machine_ios_pane: a too-new app wasn't refused"; state yes error; return 1; }
  check test "$(readlink "$KANNA_STATE_DIR"/ios-apps/*/Fake.app/Sub/Link)" == Fake || { echo "machine_ios_pane: the link didn't arrive"; return 1; }
  check test -x "$(echo "$KANNA_STATE_DIR"/ios-apps/*/Fake.app/Fake)" || { echo "machine_ios_pane: the executable bit didn't arrive"; return 1; }
  wait "$restarting"
  vmk open --window new ios --name again --app "$fake" --no-wait >/dev/null || { echo "machine_ios_pane line $LINENO"; return 1; }
  check wait_for 20 eval '[[ "$(state again error)" == *"needs iOS 99.0"* ]]' || { echo "machine_ios_pane: approval didn't hold for vm until the app quit"; state again error; return 1; }
  stop_app; start_app || { echo "machine_ios_pane line $LINENO"; return 1; }
  vmk restart yes >/dev/null 2>&1 &
  restarting=$!
  check wait_for 20 eval '[[ "$(ask false)" == True ]]' || { echo "machine_ios_pane: a relaunched app didn't ask again"; return 1; }
  wait "$restarting"
  kill "$vm_pid"
}

scenario machine_remote_task M4
machine_remote_task() {
  local vm vm_pid
  machine_vm machine_remote_task || return 1
  local repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/team/notes"
  mkdir -p "$repo" && git -C "$repo" init -q -b main && git -C "$repo" -c user.email=e@e -c user.name=e commit -q --allow-empty -m first && git -C "$repo" remote add origin https://example.com/team/notes.git || { echo "machine_remote_task line $LINENO"; return 1; }
  repo="$(cd "$repo" && pwd -P)"
  local opened; opened="$(cd / && vmk "$repo")" && [[ "$opened" == "opened d1 on vm:$repo" ]] || { echo "machine_remote_task: a Desk on vm's project: $opened"; return 1; }
  desk() { raw "{\"id\":1,\"cmd\":\"debug.desk\",\"args\":{\"window\":\"${2:-d1}\"}}" | field "$1"; }
  check wait_for 10 eval '[[ "$(desk lead)" == term-*@vm ]]' || { echo "machine_remote_task: the Desk's planner isn't on vm"; desk lead; vmk workspace list --all; return 1; }
  local planner; planner="$(desk lead)"
  check test "$(vmk workspace list --all --json | python3 -c 'import json, sys; print(sum(1 for w in json.load(sys.stdin)["workspaces"] if w.get("where") == {"planner": "mbp"}))')" == 1 || { echo "machine_remote_task: vm's planner isn't claimed by mbp"; vmk workspace list --all --json; return 1; }
  check test "$(kanna workspace list --all --json | python3 -c 'import json, sys; print(len(json.load(sys.stdin)["workspaces"]))')" == 0 || { echo "machine_remote_task: the planner ran on this Mac"; return 1; }
  check wait_for 10 eval '[[ "$(desk header)" == "Planning · $repo · main" ]]' || { echo "machine_remote_task: header"; desk header; return 1; }

  (cd "$repo" && KANNA_TERMINAL="${planner%@vm}" vmk task new "Remote work" "Change the notes") >/dev/null || { echo "machine_remote_task line $LINENO"; return 1; }
  local task; task="$(sqlite3 -readonly "$vm/state/kanna.db" "select id from tasks order by rowid limit 1")@vm"
  check wait_for 10 eval '[[ "$(desk shelf)" == "[\"$task\"]" ]]' || { echo "machine_remote_task: the Desk view's Shelf doesn't list vm's task"; desk shelf; return 1; }
  raw '{"id":1,"cmd":"debug.click","args":{"shelf":"'"$task"'","window":"d1"}}' >/dev/null
  check wait_for 10 eval '[[ "$(desk tasks.0.title)" == "Remote work" && "$(desk tasks.0.task)" == term-* ]]' || { echo "machine_remote_task: starting vm's task didn't put it on the Shelf"; desk tasks; desk note; return 1; }
  local agent; agent="$(desk tasks.0.task)"
  [[ "$agent" == term-*@vm ]] || { echo "machine_remote_task: the task's agent isn't vm's: $agent"; return 1; }
  check test "$(desk places.0)" == "vm · Direct · LAN" || { echo "machine_remote_task: the Shelf's tooltips"; desk places; return 1; }
  check test "$(vmk task list --all --json | python3 -c 'import json, sys; r = json.load(sys.stdin); print([t.get("machine") for t in r["tasks"]])')" == "['vm']" || { vmk task list --all --json; return 1; }
  raw '{"id":1,"cmd":"debug.click","args":{"task":"'"$agent"'","window":"d1"}}' >/dev/null
  check wait_for 5 eval '[[ "$(desk window.dock.pane)" == "$agent" ]]' || { echo "machine_remote_task: pulling vm's task didn't dock its agent"; raw '{"id":1,"cmd":"debug.desk","args":{"window":"d1"}}'; return 1; }
  check wait_for 10 eval 'vmk read "${agent%@vm}" | grep -q mock-agent' || { vmk read "${agent%@vm}"; return 1; }

  vraw '{"id":1,"cmd":"debug.type","args":{"pane":"'"${agent%@vm}"'","text":"typed from the mac\r"}}' >/dev/null
  check wait_for 5 eval 'vmk read "${agent%@vm}" | grep -q "typed from the mac"' || { echo "machine_remote_task: typing into vm's agent didn't reach it"; vmk read "${agent%@vm}"; return 1; }
  check wait_for 5 eval 'raw "{\"id\":1,\"cmd\":\"debug.text\",\"args\":{\"pane\":\"$agent\"}}" | field text | grep -q "typed from the mac"' || { echo "machine_remote_task: the app's view of vm's agent didn't show its output"; raw "{\"id\":1,\"cmd\":\"debug.text\",\"args\":{\"pane\":\"$agent\"}}" | cut -c1-600; return 1; }

  local worktree="$repo/.kanna-worktrees/${task%@vm}"
  echo "remote change" >"$worktree/notes.txt"
  local diffopen; diffopen="$(cd "$worktree" && KANNA_TERMINAL="${agent%@vm}" vmk open diff --tab --name remote-diff --json)" || { echo "machine_remote_task line $LINENO"; return 1; }
  local diff; diff="$(echo "$diffopen" | field pane.id)@vm"
  diffpane() { raw "{\"id\":1,\"cmd\":\"debug.diff\",\"args\":{\"pane\":\"$diff\"}}" | field "$1"; }
  check wait_for 10 eval '[[ "$(diffpane files)" == *notes.txt* ]]' || { echo "machine_remote_task: the app doesn't show vm's diff"; raw "{\"id\":1,\"cmd\":\"debug.diff\",\"args\":{\"pane\":\"$diff\"}}"; return 1; }
  check test "$(desk window.dock.pane)" == "$agent" || { echo "machine_remote_task: the diff moved the agent"; return 1; }
  local difftab; difftab="$(echo "$diffopen" | field tab)"
  raw '{"id":1,"cmd":"debug.rename","args":{"tab":"'"$difftab"'@vm","title":"term-1@vm"}}' | grep -q '"ok":true' || { echo "machine_remote_task line $LINENO"; return 1; }
  check wait_for 5 eval 'vmk workspace list --all --json | grep -q "\"term-1@vm\""' || { echo "machine_remote_task: a remote tab's title that looks like an ID lost its suffix through the app"; vmk workspace list --all --json; return 1; }
  sleep 0.5; snap d1 machine_remote_task >/dev/null

  check test "$(desk pages)" == '[]' || { echo "machine_remote_task: a task's Desk shows the Shelf or Machines tab"; desk pages; return 1; }
  check test "$(desk headerTip)" == "vm · Direct · LAN" || { echo "machine_remote_task: the agent header's tooltip"; desk headerTip; return 1; }
  check test "$(desk header)" == "${task%@vm} · vm" || { echo "machine_remote_task: the agent header"; desk header; return 1; }
  local first last; first="$(desk window.tabs.0.id)"; last="$(desk window.tabs | python3 -c 'import json, sys; print(json.load(sys.stdin)[-1]["id"])')"
  raw '{"id":1,"cmd":"debug.click","args":{"tab":"'"$first"'"}}' >/dev/null
  check wait_for 5 eval '[[ "$(desk window.tab)" == "$first" ]]' || { echo "machine_remote_task line $LINENO"; return 1; }
  raw '{"id":1,"cmd":"debug.menu","args":{"item":"Previous Tab"}}' >/dev/null
  check wait_for 5 eval '[[ "$(desk window.tab)" == "$last" ]]' || { echo "machine_remote_task: Previous Tab from a task's first tab didn't wrap to its last"; desk window.tab; return 1; }
  check test "$(desk page) $(desk machinesPage)" == "False False" || { echo "machine_remote_task: Previous Tab on a task's Desk showed a fixed page"; return 1; }
  raw '{"id":1,"cmd":"debug.menu","args":{"item":"Next Tab"}}' >/dev/null
  check wait_for 5 eval '[[ "$(desk window.tab)" == "$first" ]]' || { echo "machine_remote_task: Next Tab from a task's last tab didn't wrap to its first"; desk window.tab; return 1; }
  check test "$(desk page) $(desk machinesPage)" == "False False" || { echo "machine_remote_task: Next Tab on a task's Desk showed a fixed page"; return 1; }

  raw '{"id":1,"cmd":"debug.click","args":{"deskView":"d1"}}' >/dev/null
  check wait_for 5 eval '[[ "$(desk empty)" == True && "$(desk page)" == True ]]' || { echo "machine_remote_task: parking didn't show the Desk view"; desk empty; desk page; return 1; }
  check test "$(desk pages)" == '["Desk", "Machines", "Builds", "Stats", "Schedules", "Merge queue"]' || { echo "machine_remote_task: the empty Desk's fixed tabs"; desk pages; return 1; }
  raw '{"id":1,"cmd":"debug.click","args":{"page":"Machines","window":"d1"}}' >/dev/null
  check wait_for 5 eval '[[ "$(desk machinesPage)" == True && "$(desk page)" == False ]]' || { echo "machine_remote_task: the Machines tab didn't show the Machines page"; return 1; }
  check python3 -c 'import json, sys
rows = json.loads(sys.argv[1])
assert [(r["name"], r["path"]) for r in rows] == [("mbp", "This Mac"), ("vm", "Direct · LAN")], rows
assert rows[0]["detail"].startswith("This Mac · macOS") and rows[1]["detail"].startswith("macOS") and "cores" not in rows[1]["detail"], rows
assert "local network" in rows[1]["tip"], rows' "$(desk machines)" || return 1
  raw '{"id":1,"cmd":"debug.click","args":{"page":"Desk","window":"d1"}}' >/dev/null
  check wait_for 5 eval '[[ "$(desk page)" == True && "$(desk machinesPage)" == False ]]' || { echo "machine_remote_task: the Shelf tab"; return 1; }
  raw '{"id":1,"cmd":"debug.menu","args":{"item":"Next Tab"}}' >/dev/null
  check wait_for 5 eval '[[ "$(desk machinesPage)" == True && "$(desk page)" == False ]]' || { echo "machine_remote_task: Next Tab from the Shelf tab didn't show the Machines tab"; return 1; }
  raw '{"id":1,"cmd":"debug.menu","args":{"item":"Next Tab"}}' >/dev/null
  check wait_for 5 eval '[[ "$(desk buildsPage)" == True && "$(desk machinesPage)" == False ]]' || { echo "machine_remote_task: Next Tab from the Machines tab didn't show the Builds tab"; return 1; }
  raw '{"id":1,"cmd":"debug.menu","args":{"item":"Next Tab"}}' >/dev/null
  check wait_for 5 eval '[[ "$(desk statsPage)" == True && "$(desk buildsPage)" == False ]]' || { echo "machine_remote_task: Next Tab from the Builds tab didn't show the Stats tab"; return 1; }
  raw '{"id":1,"cmd":"debug.menu","args":{"item":"Next Tab"}}' >/dev/null
  check wait_for 5 eval '[[ "$(desk schedulesPage)" == True && "$(desk statsPage)" == False ]]' || { echo "machine_remote_task: Next Tab from the Stats tab didn't show the Schedules tab"; return 1; }
  raw '{"id":1,"cmd":"debug.menu","args":{"item":"Next Tab"}}' >/dev/null
  check wait_for 5 eval '[[ "$(desk queuePage)" == True && "$(desk schedulesPage)" == False ]]' || { echo "machine_remote_task: Next Tab from the Schedules tab didn't show the Merge queue tab"; return 1; }
  raw '{"id":1,"cmd":"debug.menu","args":{"item":"Next Tab"}}' >/dev/null
  check wait_for 5 eval '[[ "$(desk page)" == True && "$(desk queuePage)" == False ]]' || { echo "machine_remote_task: Next Tab from the Merge queue tab didn't wrap to the Shelf tab"; return 1; }
  raw '{"id":1,"cmd":"debug.menu","args":{"item":"Previous Tab"}}' >/dev/null
  check wait_for 5 eval '[[ "$(desk queuePage)" == True && "$(desk page)" == False ]]' || { echo "machine_remote_task: Previous Tab from the Shelf tab didn't show the Merge queue tab"; return 1; }
  raw '{"id":1,"cmd":"debug.menu","args":{"item":"Previous Tab"}}' >/dev/null
  check wait_for 5 eval '[[ "$(desk schedulesPage)" == True && "$(desk queuePage)" == False ]]' || { echo "machine_remote_task: Previous Tab from the Merge queue tab didn't show the Schedules tab"; return 1; }
  raw '{"id":1,"cmd":"debug.menu","args":{"item":"Previous Tab"}}' >/dev/null
  check wait_for 5 eval '[[ "$(desk statsPage)" == True && "$(desk schedulesPage)" == False ]]' || { echo "machine_remote_task: Previous Tab from the Schedules tab didn't show the Stats tab"; return 1; }
  raw '{"id":1,"cmd":"debug.menu","args":{"item":"Previous Tab"}}' >/dev/null
  check wait_for 5 eval '[[ "$(desk buildsPage)" == True && "$(desk statsPage)" == False ]]' || { echo "machine_remote_task: Previous Tab from the Stats tab didn't show the Builds tab"; return 1; }
  raw '{"id":1,"cmd":"debug.menu","args":{"item":"Previous Tab"}}' >/dev/null
  check wait_for 5 eval '[[ "$(desk machinesPage)" == True && "$(desk buildsPage)" == False ]]' || { echo "machine_remote_task: Previous Tab from the Builds tab didn't show the Machines tab"; return 1; }
  sleep 0.5; snap d1 machine_remote_machines >/dev/null

  raw '{"id":1,"cmd":"debug.menu","args":{"item":"Show Active Task"}}' >/dev/null
  check wait_for 5 eval '[[ "$(desk window.dock.pane)" == "$agent" ]]' || { echo "machine_remote_task: Show Active Task from the Machines page didn't show vm's task"; return 1; }
  check wait_for 5 eval '[[ "$(desk pages)" == "[]" && "$(desk machinesPage)" == False && "$(desk page)" == False ]]' || { echo "machine_remote_task: pulling a task from the Machines page left a fixed tab or page"; desk pages; return 1; }

  kill "$vm_pid"; wait_for 10 eval '! kill -0 '"$vm_pid" || { echo "machine_remote_task: vm's daemon didn't stop"; return 1; }
  check wait_for 10 eval '[[ "$(machines links.0.attached)" == False ]]' || { echo "machine_remote_task: the app didn't see vm go"; return 1; }
  check wait_for 5 eval '[[ "$(desk headerTip)" == "vm · Offline" && "$(desk header)" == "${task%@vm} · vm  offline since "* ]]' || { echo "machine_remote_task: an offline task's header"; desk header; desk headerTip; return 1; }
  check test "$(desk window.dock.pane)" == "$agent" || { echo "machine_remote_task: going offline moved the task"; return 1; }
  raw '{"id":1,"cmd":"debug.type","args":{"pane":"'"$agent"'","text":"lost while offline\r"}}' >/dev/null
  stop_app; start_app || { echo "machine_remote_task: the app didn't start again with vm's Desk saved and vm offline"; return 1; }
  sleep 1; check app_attached || { echo "machine_remote_task: the app didn't survive restoring vm's Desk while vm is offline"; tail -5 "$out/app.log"; return 1; }
  KANNA_MACHINE_PORT="$(head -1 "$KANNA_STATE_DIR/offer" | field port)" KANNA_SOCKET="$vm/kanna.sock" KANNA_STATE_DIR="$vm/state" KANNA_KEEPER="$bin/kanna-keeper" "$bin/kanna-daemon" >>"$out/daemon-vm.log" 2>&1 &
  vm_pid=$!
  check wait_for 30 eval '[[ "$(machines links.0.attached)" == True ]]' || { echo "machine_remote_task: the app didn't link to vm again"; raw '{"id":1,"cmd":"debug.machines"}'; return 1; }
  check wait_for 5 eval '[[ "$(desk headerTip)" == "vm · Direct · LAN" && "$(desk header)" == "${task%@vm} · vm" ]]' || { echo "machine_remote_task: the task didn't come back online"; desk header; return 1; }
  check test "$(desk window.dock.pane) $(desk tasks)" == "$agent []" || { echo "machine_remote_task: reconnecting changed the Desk"; desk tasks; return 1; }
  ! vmk read "${agent%@vm}" | grep -q "lost while offline" || { echo "machine_remote_task: input typed while offline was queued"; return 1; }
  vraw '{"id":1,"cmd":"debug.type","args":{"pane":"'"${agent%@vm}"'","text":"back online\r"}}' >/dev/null
  check wait_for 5 eval 'vmk read "${agent%@vm}" | grep -q "back online"' || { echo "machine_remote_task: input after reconnecting"; return 1; }

  local clone="$KANNA_STATE_DIR/clone"
  git clone -q "$repo" "$clone" && git -C "$clone" remote set-url origin git@example.com:team/notes.git || { echo "machine_remote_task line $LINENO"; return 1; }
  clone="$(cd "$clone" && pwd -P)"
  opened="$(cd / && kanna "$clone" 2>&1)"
  [[ "$opened" == *"kanna project import $clone"* ]] || { echo "machine_remote_task: a clone of vm's project outside repos on this Mac: $opened"; return 1; }

  kanna task list --all >/dev/null || return 1
  check test "$(kanna task list --all --json | python3 -c 'import json, sys; r = json.load(sys.stdin); print([t.get("machine") for t in r["tasks"]], len(r.get("shelf") or []))')" == "['vm'] 0" || { echo "machine_remote_task: vm's task isn't this Mac's Desk task run on vm, or leaked into this Mac's Shelf"; kanna task list --all --json; return 1; }
}

scenario machine_task_by_id M4
machine_task_by_id() {
  local vm vm_pid
  machine_vm machine_task_by_id || return 1
  local repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/team/routed" agent="$KANNA_STATE_DIR/bin/claude"
  mkdir -p "$repo" "${agent%/*}/mock" && ln -sf "$mock_agent" "${agent%/*}/mock/claude" && printf '#!/bin/sh\nKANNA_AGENTS_HOME=%s exec %s "$@"\n' "$KANNA_AGENTS_HOME" "${agent%/*}/mock/claude" >"$agent" && chmod +x "$agent" || { echo "machine_task_by_id line $LINENO"; return 1; }
  git -C "$repo" init -q -b main && git -C "$repo" -c user.email=e@e -c user.name=e commit -q --allow-empty -m first && git -C "$repo" remote add origin https://example.com/team/routed.git || { echo "machine_task_by_id line $LINENO"; return 1; }
  repo="$(cd "$repo" && pwd -P)"
  local task; task="$(cd "$repo" && vmk task new "Routed" "the routed brief" --agent "$agent" --json | field task.id)" || { echo "machine_task_by_id line $LINENO"; return 1; }
  vmk task start "$task" >/dev/null || { echo "machine_task_by_id line $LINENO"; return 1; }
  local short="${task:5:4}" pane; pane="$(vmk task list --all --json | python3 -c 'import json, sys; print([t["held"] for t in json.load(sys.stdin)["shelf"] if t["id"] == sys.argv[1] and t.get("held")][0])' "$task")" || { echo "machine_task_by_id: vm's task has no pane"; vmk task list --all --json; return 1; }
  routed() { kanna read "$short" 2>&1 | tr -d '\r\n' | grep -q -- "$1"; }
  check wait_for 15 routed "the routed brief" || { echo "machine_task_by_id: reading vm's task by its ID alone"; kanna read "$short"; return 1; }
  check test "$(kanna read "task-$short" | tr -d '\r\n')" == "$(vmk read "$pane" | tr -d '\r\n')" || { echo "machine_task_by_id: task-ID and the agent's own screen differ"; return 1; }
  ! kanna read "$pane" 2>/dev/null | tr -d '\r\n' | grep -q "the routed brief" || { echo "machine_task_by_id: a plain pane ID reached vm"; return 1; }

  local picked; picked="$(kanna task pick "$short" 2>&1)" || { echo "machine_task_by_id: picking vm's task by its ID: $picked"; return 1; }
  local activated; activated="$(kanna task activate "$short" 2>&1)" || { echo "machine_task_by_id: activating vm's task by its ID: $activated"; return 1; }
  desk() { raw "{\"id\":1,\"cmd\":\"debug.desk\",\"args\":{\"window\":\"${2:-d1}\"}}" | field "$1"; }
  check wait_for 10 eval '[[ "$(desk window.dock.pane)" == "$pane@vm" ]]' || { echo "machine_task_by_id: activating didn't dock vm's agent"; raw '{"id":1,"cmd":"debug.desk","args":{"window":"d1"}}'; return 1; }
  local shot="$KANNA_STATE_DIR/routed.png" shown
  shown="$(kanna screenshot "$short" -o "$shot")" && [[ "$shown" == "$shot" ]] || { echo "machine_task_by_id: screenshot of vm's task: $shown"; return 1; }
  check test "$(head -c 4 "$shot" | xxd -p)" == 89504e47 || { echo "machine_task_by_id: the screenshot isn't a PNG saved here"; return 1; }

  local sent; sent="$(kanna task send "$short" "mock: say routed hello" 2>&1)" || { echo "machine_task_by_id: sending to vm's task: $sent"; return 1; }
  check wait_for 15 routed "peer: \[message from user\] mock: say routed hello" || { echo "machine_task_by_id: the message didn't reach vm's agent"; kanna read "$short"; vmk task messages "$task"; return 1; }
  kanna task messages "$short" | grep -q "mock: say routed hello" || { echo "machine_task_by_id: messages of vm's task"; kanna task messages "$short"; return 1; }

  vmk task stop "$task" >/dev/null || { echo "machine_task_by_id line $LINENO"; return 1; }
  kill "$vm_pid"; wait_for 10 eval '! kill -0 '"$vm_pid" || { echo "machine_task_by_id: vm's daemon didn't stop"; return 1; }
  local refused code
  refused="$(kanna read "$short" 2>&1)"; code=$?
  [[ $code == 3 && "$refused" == *"task-$short \"Routed\" runs on vm, which is unreachable"* ]] || { echo "machine_task_by_id: reading a task on an unreachable machine ($code): $refused"; return 1; }
  refused="$(kanna task send "$short" "anyone?" 2>&1)"; code=$?
  [[ $code == 3 && "$refused" == *"runs on vm, which is unreachable"* ]] || { echo "machine_task_by_id: messaging a task on an unreachable machine ($code): $refused"; return 1; }
  KANNA_SOCKET="$vm/kanna.sock" KANNA_STATE_DIR="$vm/state" KANNA_KEEPER="$bin/kanna-keeper" "$bin/kanna-daemon" >>"$out/daemon-vm.log" 2>&1 &
  vm_pid=$!
  wait_for 10 eval 'vmk task list >/dev/null 2>&1' || { echo "machine_task_by_id: vm's daemon didn't start again to stop its keeper"; return 1; }
}

scenario machine_remote_messages M4
machine_remote_messages() {
  local vm vm_pid
  machine_vm machine_remote_messages || return 1
  local repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/team/talk" agent="$KANNA_STATE_DIR/bin/claude"
  mkdir -p "$repo" "${agent%/*}/mock" && ln -sf "$mock_agent" "${agent%/*}/mock/claude" && printf '#!/bin/sh\nKANNA_AGENTS_HOME=%s exec %s "$@"\n' "$KANNA_AGENTS_HOME" "${agent%/*}/mock/claude" >"$agent" && chmod +x "$agent" || { echo "machine_remote_messages line $LINENO"; return 1; }
  git -C "$repo" init -q -b main && git -C "$repo" -c user.email=e@e -c user.name=e commit -q --allow-empty -m first && git -C "$repo" remote add origin https://example.com/team/talk.git || { echo "machine_remote_messages line $LINENO"; return 1; }
  repo="$(cd "$repo" && pwd -P)"
  held_pane() { "$1" task list --all --json | python3 -c 'import json, sys; print([t["held"] for t in json.load(sys.stdin)["shelf"] if t["id"] == sys.argv[1] and t.get("held")][0])' "$2"; }
  local task; task="$(cd "$repo" && vmk task new "Listener" "listening" --agent "$agent" --json | field task.id)" || { echo "machine_remote_messages line $LINENO"; return 1; }
  vmk task start "$task" >/dev/null || { echo "machine_remote_messages line $LINENO"; return 1; }
  local short="${task:5:4}" pane; check wait_for 10 eval 'pane="$(held_pane vmk "$task" 2>/dev/null)"' || { echo "machine_remote_messages: vm's task has no pane"; return 1; }
  heard() { vmk read "$pane" | tr -d '\r\n' | grep -q -- "$1"; }
  check wait_for 15 heard "listening" || { vmk read "$pane"; return 1; }

  local yes; yes="$(cd "$repo" && kanna task new "Sender" "sending" --agent "$agent" --json | field task.id)" && kanna task start "$yes" >/dev/null || { echo "machine_remote_messages line $LINENO"; return 1; }
  local asker; asker="$(cd "$repo" && kanna task new "Asker" "asking" --agent "$agent --permission-mode default" --json | field task.id)" && kanna task start "$asker" >/dev/null || { echo "machine_remote_messages line $LINENO"; return 1; }
  local yterm aterm; check wait_for 10 eval 'yterm="$(held_pane kanna "$yes" 2>/dev/null)" && aterm="$(held_pane kanna "$asker" 2>/dev/null)"' || { echo "machine_remote_messages: this Mac's tasks have no panes"; kanna task list --all; return 1; }
  check wait_for 15 eval 'shows "$yterm" sending && shows "$aterm" asking' || { kanna read "$yterm"; kanna read "$aterm"; return 1; }

  local sent; sent="$(cd "$repo" && KANNA_TERMINAL="$yterm" kanna task send "$short" "from a task on this Mac" 2>&1)" || { echo "machine_remote_messages: a task's message to vm: $sent"; return 1; }
  [[ "$sent" != *warning* ]] || { echo "machine_remote_messages: a task's message to vm warned: $sent"; return 1; }
  check wait_for 15 heard "peer: \[message from task-[0-9a-f]*[^]]*\] from a task on this Mac" || { echo "machine_remote_messages: vm's agent didn't read a task's message from this Mac"; vmk read "$pane"; vmk task messages "$task"; return 1; }
  sent="$(kanna task send "$short" "from you on this Mac" 2>&1)" || { echo "machine_remote_messages: your message to vm: $sent"; return 1; }
  check wait_for 15 heard "peer: \[message from user\] from you on this Mac" || { echo "machine_remote_messages: vm's agent didn't read your message"; vmk read "$pane"; return 1; }

  local opened; opened="$(cd / && kanna "$repo")" && [[ "$opened" =~ ^opened\ (d[0-9]+) ]] || { echo "machine_remote_messages: a Desk on this Mac: $opened"; return 1; }
  local d="${BASH_REMATCH[1]}" planner
  check wait_for 10 eval 'planner="$(raw "{\"id\":1,\"cmd\":\"debug.desk\",\"args\":{\"window\":\"$d\"}}" | field lead)"; [[ "$planner" == term-* ]]' || { echo "machine_remote_messages: no planner on this Mac"; return 1; }
  wait_for 10 shows "$planner" "Install Kanna's skills? \[Y/n\]" && kanna send "$planner" "n" >/dev/null
  check wait_for 10 shows "$planner" "No agent Kanna knows is installed" || { kanna read "$planner"; return 1; }
  kanna send "$planner" "$agent --dangerously-skip-permissions" >/dev/null || { echo "machine_remote_messages line $LINENO"; return 1; }
  check wait_for 10 shows "$planner" "mock-agent:" || { kanna read "$planner"; return 1; }
  sent="$(cd "$repo" && KANNA_TERMINAL="$planner" kanna task send "$short" "from the planner on this Mac" 2>&1)" || { echo "machine_remote_messages: the planner's message to vm: $sent"; return 1; }
  [[ "$sent" != *warning* ]] || { echo "machine_remote_messages: the planner's message to vm warned: $sent"; return 1; }
  check wait_for 15 heard "peer: \[message from planner\] from the planner on this Mac" || { echo "machine_remote_messages: vm's agent didn't read the planner's message"; vmk read "$pane"; vmk task messages "$task"; return 1; }

  sent="$(cd "$repo" && KANNA_TERMINAL="$aterm" kanna task send "$short" "from a prompting task" 2>&1)" || { echo "machine_remote_messages: a prompting task's message to vm: $sent"; return 1; }
  [[ "$sent" == "held: Claude holds it for your approval in its terminal: its sender runs prompting and this Claude runs bypass" ]] || { echo "machine_remote_messages: the sender wasn't told vm's Claude holds it: $sent"; return 1; }
  check wait_for 15 heard "held peer message" || { echo "machine_remote_messages: vm's Claude didn't hold the prompting task's message"; vmk read "$pane"; return 1; }
  ! heard "peer: \[message from task-[0-9a-f]*[^]]*\] from a prompting task" || { echo "machine_remote_messages: vm's Claude read a message it should hold"; return 1; }
  local list; check wait_for 10 eval 'list="$(kanna task messages "$short")"; grep -q "held .*from a prompting task" <<<"$list"' || { echo "machine_remote_messages: task messages doesn't say it's held: $list"; return 1; }
  [[ "$list" == *"held for "*": Claude holds it for your approval in its terminal: its sender runs prompting"* ]] || { echo "machine_remote_messages: task messages doesn't say why: $list"; return 1; }
  [[ "$(grep -cE "delivered .*from (a task|you|the planner) on this Mac" <<<"$list")" == 3 ]] || { echo "machine_remote_messages: the three it read aren't delivered: $list"; return 1; }
}

scenario project_import M4
project_import() {
  start_daemon && start_app || { echo "project_import line $LINENO"; return 1; }
  local outside="$KANNA_STATE_DIR/work/notes" repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/local/app" agent="$KANNA_STATE_DIR/bin/claude"
  mkdir -p "$outside" "$repo" "${agent%/*}" && ln -s "$mock_agent" "$agent" || { echo "project_import line $LINENO"; return 1; }
  for dir in "$outside" "$repo"; do git -C "$dir" init -q -b main && git -C "$dir" -c user.email=e@e -c user.name=e commit -q --allow-empty -m first || { echo "project_import line $LINENO"; return 1; }; done
  outside="$(cd "$outside" && pwd -P)"; repo="$(cd "$repo" && pwd -P)"
  touch "$KANNA_STATE_DIR/mock-trust" && jq -n --arg repo "$repo" '{numStartups: 3, projects: {($repo): {hasTrustDialogAccepted: true}}}' >"$KANNA_AGENTS_HOME/.claude.json" || { echo "project_import line $LINENO"; return 1; }
  local refused; refused="$(cd "$outside" && kanna task new "Outside" "hi" 2>&1)" && { echo "project_import: a task was made outside repos"; return 1; }
  [[ "$refused" == *"isn't in "*"import a copy there with \`kanna project import $outside\` (to "*"/.kanna-v4/repos/local/notes)"* ]] || { echo "project_import: task new outside repos: $refused"; return 1; }
  refused="$(cd / && kanna "$outside" 2>&1)" && { echo "project_import: a Desk opened outside repos"; return 1; }
  [[ "$refused" == *"kanna project import $outside"* ]] || { echo "project_import: kanna PATH outside repos: $refused"; return 1; }

  (cd "$repo" && kanna task new "Importing" "hello importing" --agent "$agent") >/dev/null || { echo "project_import line $LINENO"; return 1; }
  [[ "$(kanna task start "$(tid 1)")" == "started $(sid 1) on the Shelf: term-"* ]] || { echo "project_import: the task didn't start"; return 1; }
  check wait_for 5 shows "Importing" "hello importing" || { echo "project_import: the agent didn't get its first message"; kanna read "Importing"; return 1; }
  local task worktree session; task="$(pane "Importing" id)"; worktree="$repo/.kanna-worktrees/$(tid 1)"
  session="$(kanna read "Importing" | tr -d '\r\n' | sed -n 's/.*--session-id *\([0-9a-f-]\{36\}\).*/\1/p')"
  [[ "$session" =~ ^[0-9a-f-]{36}$ ]] || { echo "project_import: the task started without a session"; kanna read "Importing"; return 1; }
  local claude="$KANNA_AGENTS_HOME/.claude/projects" encoded; encoded() { tr -c 'A-Za-z0-9\n' - <<<"$1"; }
  mkdir -p "$claude/$(encoded "$worktree")" "$claude/$(encoded "$repo")/memory" || { echo "project_import line $LINENO"; return 1; }
  echo '{"said":"importing"}' >"$claude/$(encoded "$worktree")/$session.jsonl" && echo remember >"$claude/$(encoded "$repo")/memory/MEMORY.md" || { echo "project_import line $LINENO"; return 1; }
  KANNA_TERMINAL="$task" kanna open --name side --cmd 'pwd -P; exec cat' >/dev/null || { echo "project_import line $LINENO"; return 1; }
  kanna open --window new --name plain --cwd "$repo" --cmd 'pwd -P; exec cat' >/dev/null || { echo "project_import line $LINENO"; return 1; }
  check wait_for 5 unwrapped side "$worktree" && check wait_for 5 unwrapped plain "$repo" || { kanna read side; kanna read plain; return 1; }

  local g=(git -c user.email=e@e -c user.name=e -C "$repo")
  echo one >"$repo/kept.txt" && "${g[@]}" add kept.txt && "${g[@]}" commit -q -m kept || { echo "project_import line $LINENO"; return 1; }
  echo stashed >"$repo/kept.txt" && "${g[@]}" stash -q && echo uncommitted >"$repo/kept.txt" && echo untracked >"$repo/new.txt" && echo "task work" >"$worktree/wip.txt" || { echo "project_import line $LINENO"; return 1; }
  git -C "$repo" remote add origin https://example.com/team/app.git || return 1
  refused="$(cd "$repo" && kanna task new "Late" "hi" 2>&1)" && { echo "project_import: a task was made in a project that's out of its place"; return 1; }
  [[ "$refused" == *"isn't at its place in "*"kanna project import "*"/.kanna-v4/repos/local/app"*"/.kanna-v4/repos/team/app)"* ]] || { echo "project_import: a new origin is a new place: $refused"; return 1; }
  refused="$(KANNA_TERMINAL="$(pane plain id)" kanna project import "$repo" 2>&1)" && { echo "project_import: the import ran from a terminal it stops"; return 1; }
  [[ "$refused" == *"run kanna project import from a terminal outside it"* ]] || { echo "project_import: $refused"; return 1; }

  local summed; summed() { (cd "$1" && git status --porcelain=v2 --branch && git rev-parse HEAD 'stash@{0}' && git stash list && find . | LC_ALL=C sort && find . -type f -print0 | LC_ALL=C sort -z | xargs -0 shasum); }
  local before; before="$(summed "$repo")" || { echo "project_import line $LINENO"; return 1; }
  local imported there="$KANNA_AGENTS_HOME/.kanna-v4/repos/team/app"
  there="$(cd "${there%/team/app}" && pwd -P)/team/app"
  imported="$(cd / && kanna project import "$repo")" || { echo "project_import: the import failed: $imported"; return 1; }
  [[ "$imported" == "imported $repo into $there"* && "$imported" == *"copied with it: 1 worktree, 2 Claude folders, Claude's trust in the folder"* && "$imported" == *"started again there: $(sid 1), term-"* && "$imported" == *"$repo is as it was, and Kanna won't open it: delete it once you're happy with the copy."* ]] || { echo "project_import: $imported"; return 1; }
  local newtree="$there/.kanna-worktrees/$(tid 1)"
  check wait_for 10 eval '[[ "$(kanna read Importing | tr -d "\r\n")" == *"resumed $session"* ]]' || { echo "project_import: the agent didn't resume its conversation"; kanna read Importing; return 1; }
  check test "$(cd "$(pane Importing cwd)" && pwd -P)" == "$newtree" || { echo "project_import: the agent isn't in the copy's worktree"; pane Importing cwd; return 1; }
  check test "$(jq -r --arg there "$there" '.projects[$there].hasTrustDialogAccepted' "$KANNA_AGENTS_HOME/.claude.json")" == true || { echo "project_import: Claude doesn't trust the copy"; cat "$KANNA_AGENTS_HOME/.claude.json"; return 1; }
  check spaceless Importing "--disallowedTools=SendMessage --resume $session" || { echo "project_import: the resumed agent can reach other agents only by Claude's session names"; kanna read Importing; return 1; }
  check test "$(summed "$repo")" == "$before" || { echo "project_import: the original changed"; diff <(echo "$before") <(summed "$repo"); return 1; }
  check test "$(cat "$there/kept.txt") $(cat "$there/new.txt") $(cat "$newtree/wip.txt")" == "uncommitted untracked task work" || { echo "project_import: the copy lacks the uncommitted or untracked work"; return 1; }
  check test "$(git -C "$there" rev-parse HEAD 'stash@{0}')" == "$(git -C "$repo" rev-parse HEAD 'stash@{0}')" || { echo "project_import: the copy's HEAD or stash"; return 1; }
  check test "$(git -C "$there" status --porcelain)" == "$(git -C "$repo" status --porcelain)" || { echo "project_import: the copy's git status"; return 1; }
  check test "$(git -C "$newtree" rev-parse --path-format=absolute --git-common-dir)" == "$there/.git" || { echo "project_import: the copy's worktree isn't the copy's"; return 1; }
  check test "$(git -C "$worktree" rev-parse --path-format=absolute --git-common-dir)" == "$repo/.git" || { echo "project_import: the original's worktree isn't the original's any more"; return 1; }
  check test -f "$claude/$(encoded "$newtree")/$session.jsonl" -a -f "$claude/$(encoded "$worktree")/$session.jsonl" || { echo "project_import: Claude's conversation wasn't copied"; ls "$claude"; return 1; }
  check test "$(cat "$claude/$(encoded "$there")/memory/MEMORY.md") $(cat "$claude/$(encoded "$repo")/memory/MEMORY.md")" == "remember remember" || { echo "project_import: Claude's memory wasn't copied"; ls -R "$claude"; return 1; }
  check wait_for 5 is side state running && check wait_for 5 unwrapped side "$newtree" || { echo "project_import: the task's terminal didn't start again in the copy"; kanna read side; return 1; }
  check wait_for 5 is plain state running && check wait_for 5 unwrapped plain "$there" || { echo "project_import: the shell didn't start again in the copy"; kanna read plain; return 1; }
  (cd "$there" && kanna task list) | placed | grep -qE "^$(sid 1) +Importing +Shelf +(idle|working|running)" || { (cd "$there" && kanna task list); return 1; }
  check test "$(sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select repo || ' ' || json_extract(doc, '$.folder') from tasks")" == "$there $newtree" || { echo "project_import: kanna.db still names the original"; return 1; }
  KANNA_TERMINAL="$(pane Importing id)" kanna task send planner "after the import" >/dev/null || { echo "project_import: the resumed task can't message its planner"; return 1; }
  check test "$(sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select repo from messages where recipient = 'planner' and text = 'after the import'")" == "$there" || { echo "project_import: the message isn't for the copy's planner"; sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select * from messages"; return 1; }
  local opened; opened="$(cd / && kanna "$there")" && [[ "$opened" == "opened d"*" on $there" ]] || { echo "project_import: a Desk on the copy: $opened"; return 1; }
  refused="$(cd / && kanna "$repo" 2>&1)" && { echo "project_import: a Desk opened on the original"; return 1; }
  (cd "$there" && kanna task new "Next" "hi") >/dev/null || { echo "project_import: a task in the copy"; return 1; }
  refused="$(cd / && kanna project import "$there" 2>&1)"; [[ "$refused" == *"is in its place already"* ]] || { echo "project_import: $refused"; return 1; }
  refused="$(cd / && kanna project import "$repo" 2>&1)"; [[ "$refused" == *"is already there"* || "$refused" == *"both clones of example.com/team/app"* ]] || { echo "project_import: importing the original again: $refused"; return 1; }
}

scenario machine_shelf_order M4
machine_shelf_order() {
  local vm vm_pid
  machine_vm machine_shelf_order || return 1
  local repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/team/notes"
  mkdir -p "$repo" && git -C "$repo" init -q -b main && git -C "$repo" -c user.email=e@e -c user.name=e commit -q --allow-empty -m first && git -C "$repo" remote add origin https://example.com/team/notes.git || { echo "machine_shelf_order line $LINENO"; return 1; }
  repo="$(cd "$repo" && pwd -P)"
  local opened; opened="$(cd / && kanna "$repo")" && [[ "$opened" == "opened d1 on $repo" ]] || { echo "machine_shelf_order: a Desk on the project: $opened"; return 1; }
  desk() { raw "{\"id\":1,\"cmd\":\"debug.desk\",\"args\":{\"window\":\"d1\"}}" | field "$1"; }
  (cd "$repo" && kanna task new "Mac first") >/dev/null || { echo "machine_shelf_order line $LINENO"; return 1; }
  (cd "$repo" && vmk task new "VM second") >/dev/null || { echo "machine_shelf_order line $LINENO"; return 1; }
  (cd "$repo" && kanna task new "Mac third") >/dev/null || { echo "machine_shelf_order line $LINENO"; return 1; }
  (cd "$repo" && vmk task new "VM fourth") >/dev/null || { echo "machine_shelf_order line $LINENO"; return 1; }
  local mac vms ordered
  mac=($(sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select id from tasks order by made_at"))
  vms=($(sqlite3 -readonly "$vm/state/kanna.db" "select id from tasks order by made_at"))
  ordered="[\"${mac[0]}\", \"${vms[0]}@vm\", \"${mac[1]}\", \"${vms[1]}@vm\"]"
  check wait_for 10 eval '[[ "$(desk shelf)" == "$ordered" ]]' || { echo "machine_shelf_order: the Desk view's Shelf isn't oldest first across machines: want $ordered"; desk shelf; return 1; }
  check wait_for 10 eval '(cd "$repo" && kanna task list) | grep -q "VM second.* on vm"' || { echo "machine_shelf_order: kanna task list doesn't keep vm's tasks in their own section"; (cd "$repo" && kanna task list); return 1; }
}

scenario machine_granted_shelf M4
machine_granted_shelf() {
  local vm vm_pid
  machine_vm machine_granted_shelf || return 1
  local repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/team/notes"
  mkdir -p "$repo" && git -C "$repo" init -q -b main && git -C "$repo" -c user.email=e@e -c user.name=e commit -q --allow-empty -m first && git -C "$repo" remote add origin https://example.com/team/notes.git || { echo "machine_granted_shelf line $LINENO"; return 1; }
  repo="$(cd "$repo" && pwd -P)"
  local opened; opened="$(cd / && kanna "$repo")" && [[ "$opened" == "opened d1 on $repo" ]] || { echo "machine_granted_shelf: a Desk on the project: $opened"; return 1; }
  desk() { raw "{\"id\":1,\"cmd\":\"debug.desk\",\"args\":{\"window\":\"d1\"}}" | field "$1"; }
  vmshelf() { vmk task list --all --json | python3 -c 'import json, sys; print(" ".join(t["id"] for t in json.load(sys.stdin)["shelf"]))'; }
  (cd "$repo" && kanna task new "Granted first" --on vm) >/dev/null || { echo "machine_granted_shelf line $LINENO"; return 1; }
  local first; first="$(tid 1)"
  check wait_for 10 eval '[[ "$(desk shelf)" == "[\"$first\"]" ]]' || { echo "machine_granted_shelf: the Desk view's Shelf doesn't list this Mac's task"; desk shelf; return 1; }
  machine_runners 2
  check wait_for 30 eval '[[ "$(vmshelf)" == "$first" ]]' || { echo "machine_granted_shelf: vm wasn't granted the task"; vmshelf; tail -20 "$out/daemon-vm.log"; return 1; }
  check wait_for 10 eval '[[ "$(desk shelf)" == "[\"$first@vm\"]" ]]' || { echo "machine_granted_shelf: a task granted to vm isn't on the Desk view's Shelf as vm's"; desk shelf; return 1; }

  local port; port="$(vmk machine list --json | field port)"
  kill "$vm_pid"; wait_for 10 eval '! kill -0 '"$vm_pid" || { echo "machine_granted_shelf: vm's daemon didn't stop"; return 1; }
  check wait_for 10 eval '[[ "$(machines links.0.attached)" == False ]]' || { echo "machine_granted_shelf: the app didn't see vm go"; return 1; }
  KANNA_SOCKET="$vm/kanna.sock" KANNA_STATE_DIR="$vm/state" KANNA_KEEPER="$bin/kanna-keeper" "$bin/kanna-daemon" >>"$out/daemon-vm.log" 2>&1 &
  vm_pid=$!
  check wait_for 5 test -S "$vm/kanna.sock" || { echo "machine_granted_shelf: vm's daemon didn't start again"; return 1; }
  [[ "$(vmk machine list --json | field port)" != "$port" ]] || { echo "machine_granted_shelf: vm came back on its old port $port"; return 1; }
  check wait_for 30 eval '[[ "$(machines links.0.attached)" == True ]]' || { echo "machine_granted_shelf: the app didn't link to vm again"; raw '{"id":1,"cmd":"debug.machines"}'; return 1; }

  (cd "$repo" && kanna task new "Granted after the restart" --on vm) >/dev/null || { echo "machine_granted_shelf line $LINENO"; return 1; }
  local second; second="$(tid 2)"
  check wait_for 30 eval '[[ "$(vmshelf)" == "$first $second" ]]' || { echo "machine_granted_shelf: vm wasn't granted the second task"; vmshelf; tail -20 "$out/daemon-vm.log"; return 1; }
  check wait_for 10 eval '[[ "$(desk shelf)" == "[\"$first@vm\", \"$second@vm\"]" ]]' || { echo "machine_granted_shelf: a task granted to vm after its daemon restarted isn't on the Desk view's Shelf"; desk shelf; return 1; }
  sleep 0.5; snap d1 machine_granted_shelf >/dev/null
}

scenario machine_remote_files M4
machine_remote_files() {
  local vm vm_pid
  machine_vm machine_remote_files || return 1
  local repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/team/specs"
  mkdir -p "$repo/docs" "$repo/src" && git -C "$repo" init -q -b main || return 1
  printf '# Spec\n\nThe keeper hands terminals over.\n\n![the stack](stack.png)\n\nSee [the other doc](other.md).\n' >"$repo/docs/spec.md"
  printf '# Other\n\nAnother doc.\n' >"$repo/docs/other.md"
  printf 'fn main() {\n    println!("remote");\n}\n' >"$repo/src/main.rs"
  python3 - "$repo/docs/stack.png" <<'PY'
import struct, sys, zlib
chunk = lambda kind, data: struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
rows = b"".join(b"\0" + b"\xff\x3b\x30" * 8 for _ in range(8))
open(sys.argv[1], "wb").write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 8, 8, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))
PY
  git -C "$repo" add -A && git -C "$repo" -c user.email=e@e -c user.name=e commit -q -m first && git -C "$repo" remote add origin https://example.com/team/specs.git || { echo "machine_remote_files line $LINENO"; return 1; }
  repo="$(cd "$repo" && pwd -P)"
  (cd / && vmk "$repo") >/dev/null || { echo "machine_remote_files line $LINENO"; return 1; }
  desk() { raw "{\"id\":1,\"cmd\":\"debug.desk\",\"args\":{\"window\":\"d1\"}}" | field "$1"; }
  check wait_for 10 eval '[[ "$(desk lead)" == term-*@vm ]]' || { echo "machine_remote_files: the Desk's planner isn't on vm"; return 1; }
  local planner; planner="$(desk lead)"
  (cd "$repo" && KANNA_TERMINAL="${planner%@vm}" vmk task new "Remote spec" "Review the spec") >/dev/null || { echo "machine_remote_files line $LINENO"; return 1; }
  local task; task="$(sqlite3 -readonly "$vm/state/kanna.db" "select id from tasks order by rowid limit 1")@vm"
  check wait_for 10 eval '[[ "$(desk shelf)" == "[\"$task\"]" ]]' || { echo "machine_remote_files: the Desk view's Shelf doesn't list vm's task"; return 1; }
  raw '{"id":1,"cmd":"debug.click","args":{"shelf":"'"$task"'","window":"d1"}}' >/dev/null
  check wait_for 10 eval '[[ "$(desk tasks.0.title)" == "Remote spec" && "$(desk tasks.0.task)" == term-* ]]' || { echo "machine_remote_files: starting vm's task"; desk tasks; return 1; }
  local agent; agent="$(desk tasks.0.task)"
  raw '{"id":1,"cmd":"debug.click","args":{"task":"'"$agent"'","window":"d1"}}' >/dev/null
  check wait_for 5 eval '[[ "$(desk window.dock.pane)" == "$agent" ]]' || { echo "machine_remote_files: pulling vm's task"; return 1; }
  local worktree="$repo/.kanna-worktrees/${task%@vm}"
  check wait_for 10 test -f "$worktree/docs/spec.md" || { echo "machine_remote_files: no worktree"; return 1; }
  printf '# Spec\n\nThe keeper hands terminals over. SENDME to the app.\n\n![the stack](stack.png)\n\nSee [the other doc](other.md).\n' >"$worktree/docs/spec.md"
  rv() { (cd "$worktree" && KANNA_TERMINAL="${agent%@vm}" vmk "$@"); }

  local spec; spec="$(rv open md docs/spec.md --tab --name spec --json | field pane.id)@vm" || { echo "machine_remote_files line $LINENO"; return 1; }
  rv markup spec | grep -qF "comments on in" || { echo "machine_remote_files: markup on vm's doc"; return 1; }
  md() { raw "{\"id\":1,\"cmd\":\"debug.md\",\"args\":{\"pane\":\"$spec\"${1:-}}}"; }
  check wait_for 10 eval 'md | field text | grep -qF "[image]"' || { echo "machine_remote_files: vm's image didn't show"; md | field text; return 1; }
  check wait_for 5 eval '[[ "$(md | field name) $(md | field markup) $(md | field agent)" == "docs/spec.md True $agent" ]]' || { echo "machine_remote_files: the doc's name, comments and agent"; md; return 1; }
  thread() { md | field threads | python3 -c 'import json, sys
t = [t for t in json.load(sys.stdin) if t["id"] == sys.argv[1]]
v = t[0][sys.argv[2]] if t else None
print(len(v) if isinstance(v, list) else v)' "$1" "$2"; }
  local at; at="$(md | field text | python3 -c 'import sys; print(sys.stdin.read().index("SENDME"))')"
  md ",\"select\":[$at,6]" >/dev/null
  key cmd+return; check wait_for 2 eval '[[ "$(md | field box)" == new ]]' || { echo "machine_remote_files: no comment box"; md; return 1; }
  raw '{"id":1,"cmd":"debug.type","args":{"focused":true,"text":"Please fix"}}' >/dev/null
  key cmd+return
  check wait_for 5 eval '[[ "$(thread c1 status)" == sent ]]' || { echo "machine_remote_files: the comment wasn't sent"; md | field threads; return 1; }
  check test -f "$worktree/.kanna/docs/docs__spec.md.json" || { echo "machine_remote_files: the thread wasn't saved on vm"; return 1; }
  check wait_for 5 eval 'vmk read "${agent%@vm}" | tr -d "\\n" | grep -qF "kanna comment c1 · docs/spec.md:3"' || { echo "machine_remote_files: the comment didn't reach vm's agent"; vmk read "${agent%@vm}"; return 1; }
  rv markup reply c1 --doc "$worktree/docs/spec.md" "Fixed on vm." >/dev/null || { echo "machine_remote_files line $LINENO"; return 1; }
  check wait_for 5 eval '[[ "$(thread c1 messages)" == 2 ]]' || { echo "machine_remote_files: vm's reply didn't reach the app"; md | field threads; return 1; }
  sleep 0.5; snap d1 machine_remote_files >/dev/null
  local shot; shot="$(rv screenshot spec -o "$vm/spec.png")" || { echo "machine_remote_files: screenshot from vm: $shot"; return 1; }
  [[ "$shot" == *"$vm/spec.png"* && "$(head -c 4 "$vm/spec.png" | tail -c 3)" == PNG ]] || { echo "machine_remote_files: vm's screenshot wasn't written where it asked: $shot"; return 1; }
  ! rv screenshot spec -o "$vm/spec.png" >/dev/null 2>&1 || { echo "machine_remote_files: a screenshot replaced a file without --force"; return 1; }
  python3 - "$worktree/docs" <<'PY'
import shutil, sys
for i in range(20): shutil.copy(sys.argv[1] + "/stack.png", f"{sys.argv[1]}/p{i}.png")
open(sys.argv[1] + "/pictures.md", "w").write("# Pictures\n\n" + "\n\n".join(f"![p{i}](p{i}.png)" for i in range(20)) + "\n")
PY
  local pictures; pictures="$(rv open md docs/pictures.md --tab --name pictures --json | field pane.id)@vm" || { echo "machine_remote_files line $LINENO"; return 1; }
  images() { raw "{\"id\":1,\"cmd\":\"debug.md\",\"args\":{\"pane\":\"$pictures\"}}" | field images | python3 -c 'import json, sys; s = json.load(sys.stdin); print(len(s), max(s) if s else None)'; }
  check wait_for 10 eval '[[ "$(images)" == "20 [8, 8]" ]]' || { echo "machine_remote_files: vm's 20 images didn't show: $(images)"; return 1; }
  counted() { vmk machine list --json | python3 -c 'import json, sys
print(sum(t["relayed"] + t["direct"] for p in json.load(sys.stdin)["peers"] if not p.get("me") for k, t in p["traffic"]["kinds"].items() if k == "app"))'; }
  sleep 6
  local before after; before="$(counted)"; sleep 11; after="$(counted)"
  echo "machine_remote_files: the app's link carried $((after - before)) bytes in 11 idle seconds"
  check test "$before" -gt 0 || { echo "machine_remote_files: vm counts nothing for the app"; vmk machine list; return 1; }
  check test $((after - before)) -lt 30000 || { echo "machine_remote_files: an idle doc with 20 images sends"; return 1; }
  python3 - "$worktree/docs/p3.png" <<'PY'
import struct, sys, zlib
chunk = lambda kind, data: struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
rows = b"".join(b"\0" + b"\x30\x80\xff" * 16 for _ in range(12))
open(sys.argv[1], "wb").write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 16, 12, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))
PY
  check wait_for 3 eval '[[ "$(images)" == "20 [16, 12]" ]]' || { echo "machine_remote_files: vm's changed image didn't show: $(images)"; return 1; }
  rv close pictures >/dev/null || { echo "machine_remote_files line $LINENO"; return 1; }
  md ',"follow":"other.md"' >/dev/null
  check wait_for 5 eval '[[ "$(md | field name)" == docs/other.md ]] && md | field text | grep -q "Another doc"' || { echo "machine_remote_files: following a link in vm's doc"; md | field name; return 1; }
  printf '<title>Page</title><p>PAGE ON VM</p>\n' >"$worktree/docs/page.html"
  md ',"follow":"page.html"' >/dev/null
  page() { raw "{\"id\":1,\"cmd\":\"debug.web\",\"args\":{\"pane\":\"$spec\"}}"; }
  check wait_for 10 eval 'page | field text | grep -q "PAGE ON VM"' || { echo "machine_remote_files: a link to vm's page didn't show it in the doc's pane"; page; return 1; }
  rv navigate spec --back >/dev/null || { echo "machine_remote_files line $LINENO"; return 1; }
  check wait_for 5 eval '[[ "$(md | field name)" == docs/other.md ]]' || { echo "machine_remote_files: back from vm's page didn't show the doc"; return 1; }

  local diffed; diffed="$(rv open md docs/spec.md --diff main --tab --name spec-diff --json | field pane.id)@vm" || { echo "machine_remote_files line $LINENO"; return 1; }
  check wait_for 10 eval '[[ "$(raw "{\"id\":1,\"cmd\":\"debug.md\",\"args\":{\"pane\":\"$diffed\"}}" | field changes)" == 1 ]]' || { echo "machine_remote_files: vm's doc against main"; raw "{\"id\":1,\"cmd\":\"debug.md\",\"args\":{\"pane\":\"$diffed\"}}"; return 1; }
  local code; code="$(rv open code src/main.rs --tab --name code --json | field pane.id)@vm" || { echo "machine_remote_files line $LINENO"; return 1; }
  check wait_for 10 eval 'raw "{\"id\":1,\"cmd\":\"debug.code\",\"args\":{\"pane\":\"$code\"}}" | field text | grep -qF "println!(\"remote\")"' || { echo "machine_remote_files: vm's code"; return 1; }
  rv comment src/main.rs:2 "The print." >/dev/null || { echo "machine_remote_files: a comment on vm's code needs the app to snap it"; rv comment src/main.rs:2 "The print."; return 1; }
}

scenario machine_remote_web M4
machine_remote_web() {
  local vm vm_pid
  machine_vm machine_remote_web || return 1
  local repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/team/devserver"
  mkdir -p "$repo" && git -C "$repo" init -q -b main && git -C "$repo" -c user.email=e@e -c user.name=e commit -q --allow-empty -m first && git -C "$repo" remote add origin https://example.com/team/devserver.git || { echo "machine_remote_web line $LINENO"; return 1; }
  repo="$(cd "$repo" && pwd -P)"
  (cd / && vmk "$repo") >/dev/null || { echo "machine_remote_web line $LINENO"; return 1; }
  desk() { raw "{\"id\":1,\"cmd\":\"debug.desk\",\"args\":{\"window\":\"d1\"}}" | field "$1"; }
  check wait_for 10 eval '[[ "$(desk lead)" == term-*@vm ]]' || { echo "machine_remote_web: the Desk's planner isn't on vm"; return 1; }
  local planner; planner="$(desk lead)"
  (cd "$repo" && KANNA_TERMINAL="${planner%@vm}" vmk task new "Dev server" "Run the dev server") >/dev/null || { echo "machine_remote_web line $LINENO"; return 1; }
  local task; task="$(sqlite3 -readonly "$vm/state/kanna.db" "select id from tasks order by rowid limit 1")@vm"
  check wait_for 10 eval '[[ "$(desk shelf)" == "[\"$task\"]" ]]' || { echo "machine_remote_web: the Shelf doesn't list vm's task"; return 1; }
  raw '{"id":1,"cmd":"debug.click","args":{"shelf":"'"$task"'","window":"d1"}}' >/dev/null
  check wait_for 10 eval '[[ "$(desk tasks.0.title)" == "Dev server" && "$(desk tasks.0.task)" == term-* ]]' || { echo "machine_remote_web: picking vm's task didn't put it on the Desk"; return 1; }
  local agent; agent="$(desk tasks.0.task)"
  raw '{"id":1,"cmd":"debug.click","args":{"task":"'"$agent"'","window":"d1"}}' >/dev/null
  check wait_for 5 eval '[[ "$(desk window.dock.pane)" == "$agent" ]]' || { echo "machine_remote_web: activating vm's task didn't dock its agent"; return 1; }

  local worktree="$repo/.kanna-worktrees/${task%@vm}" port
  port="$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')"
  echo "hello from vm" >"$worktree/message.txt"
  local opened; opened="$(cd "$worktree" && KANNA_TERMINAL="${agent%@vm}" vmk open web "http://localhost:$port/" --tab --name devpage --json)" || { echo "machine_remote_web: opening the dev server's page: $opened"; return 1; }
  local page; page="$(echo "$opened" | field pane.id)@vm"
  web() { raw "{\"id\":1,\"cmd\":\"debug.web\",\"args\":{\"pane\":\"$page\"}}" | field "$1"; }
  tunnel() { raw '{"id":1,"cmd":"debug.machines"}' | python3 -c 'import json, sys; print(json.load(sys.stdin)["links"][0]["ports"].get(sys.argv[1], ""))' "$port"; }
  check wait_for 10 eval '[[ "$(tunnel)" =~ ^[0-9]+$ ]]' || { echo "machine_remote_web: the app opened no tunnel to vm's port $port"; raw '{"id":1,"cmd":"debug.machines"}'; return 1; }
  check wait_for 10 eval '[[ "$(web notice)" == "Waiting for localhost:$port on vm…"* ]]' || { echo "machine_remote_web: a page before its dev server is up should wait for it"; web notice; return 1; }
  (cd "$worktree" && KANNA_TERMINAL="${agent%@vm}" vmk open --tab --name devserver --cmd "python3 '$repo_root/tools/hmr-server/hmr-server.py' $port '$worktree'") >/dev/null || { echo "machine_remote_web line $LINENO"; return 1; }
  check wait_for 10 eval 'vmk read devserver | grep -q "hmr-server on"' || { echo "machine_remote_web: the task's dev server didn't start"; vmk read devserver; return 1; }
  local local_port; local_port="$(tunnel)"
  [[ "$local_port" != "$port" ]] || { echo "machine_remote_web: the tunnel listens on the dev server's own port"; return 1; }
  check wait_for 10 eval 'web text | grep -q "hello from vm"' || { echo "machine_remote_web: the web pane didn't load vm's dev server"; web url; web text; return 1; }
  check test "$(web loaded)" == "http://127.0.0.1:$local_port/" || { echo "machine_remote_web: the web pane isn't on this Mac's loopback"; web loaded; return 1; }
  check test "$(web url)" == "http://localhost:$port/" || { echo "machine_remote_web: the web pane doesn't report the dev server's own URL"; web url; return 1; }
  check web text | grep -q "served for 127.0.0.1:$local_port" || { echo "machine_remote_web: the dev server didn't see a localhost Host"; web text; return 1; }
  check wait_for 10 eval 'web text | grep -qx connected' || { echo "machine_remote_web: the page's HMR socket didn't connect"; web text; return 1; }
  vmurl() { KANNA_SOCKET="$vm/kanna.sock" pane devpage url; }
  check test "$(vmurl)" == "http://localhost:$port/" || { echo "machine_remote_web: vm's daemon doesn't keep the dev server's own URL"; vmurl; return 1; }
  sleep 0.5; snap d1 machine_remote_web >/dev/null

  echo "hot reloaded on vm" >"$worktree/message.txt"
  check wait_for 10 eval 'web text | grep -q "hot reloaded on vm"' || { echo "machine_remote_web: editing the file on vm didn't hot reload the page"; web text; return 1; }
  check web text | grep -q "hot updated" || { web text; return 1; }
  check web text | grep -q "loads 1" || { echo "machine_remote_web: the page reloaded instead of taking a hot update"; web text; return 1; }

  raw "{\"id\":1,\"cmd\":\"debug.web\",\"args\":{\"pane\":\"$page\",\"js\":\"location.href = '/next?x=2'; 1\"}}" >/dev/null
  check wait_for 10 eval 'web text | grep -q "loads 2"' || { echo "machine_remote_web: following a link on the page"; web text; return 1; }
  check wait_for 5 eval '[[ "$(vmurl)" == "http://localhost:$port/next?x=2" ]]' || { echo "machine_remote_web: a page followed in the app didn't reach vm's daemon with the dev server's own address"; vmurl; return 1; }
  raw "{\"id\":1,\"cmd\":\"debug.web\",\"args\":{\"pane\":\"$page\",\"js\":\"document.body.append('stale view'); 1\"}}" >/dev/null
  check wait_for 5 eval 'web text | grep -q "stale view"' || return 1
  local shown; shown="$(raw "{\"id\":1,\"cmd\":\"debug.web\",\"args\":{\"pane\":\"$page\",\"edit\":\"{shown}\"}}" | field editor)"
  [[ "$shown" == "http://localhost:$port/next?x=2" ]] || { echo "machine_remote_web: the URL editor shows the tunnel's address: $shown"; return 1; }
  check wait_for 10 eval 'web text | grep -q "hot reloaded on vm" && ! web text | grep -q "stale view"' || { echo "machine_remote_web: submitting the URL editor didn't load the page again"; web text; return 1; }
  check test "$(vmurl)" == "http://localhost:$port/next?x=2" || { echo "machine_remote_web: submitting the URL editor gave vm's daemon the tunnel's address"; vmurl; return 1; }

  kill "$vm_pid"; wait_for 10 eval '! kill -0 '"$vm_pid" || { echo "machine_remote_web: vm's daemon didn't stop"; return 1; }
  check wait_for 10 eval '[[ "$(machines links.0.attached)" == False ]]' || { echo "machine_remote_web: the app didn't see vm go"; return 1; }
  KANNA_MACHINE_PORT="$(head -1 "$KANNA_STATE_DIR/offer" | field port)" KANNA_SOCKET="$vm/kanna.sock" KANNA_STATE_DIR="$vm/state" KANNA_KEEPER="$bin/kanna-keeper" "$bin/kanna-daemon" >>"$out/daemon-vm.log" 2>&1 &
  vm_pid=$!
  check wait_for 30 eval '[[ "$(machines links.0.attached)" == True ]]' || { echo "machine_remote_web: the app didn't link to vm again"; return 1; }
  check test "$(tunnel)" == "$local_port" || { echo "machine_remote_web: vm coming back changed the page's origin"; tunnel; return 1; }
  echo "after vm came back" >"$worktree/message.txt"
  raw "{\"id\":1,\"cmd\":\"debug.web\",\"args\":{\"pane\":\"$page\",\"js\":\"location.reload(); 1\"}}" >/dev/null
  check wait_for 10 eval 'web text | grep -q "after vm came back"' || { echo "machine_remote_web: the page didn't load through the tunnel after vm came back"; web text; return 1; }

  stop_app; start_app || { echo "machine_remote_web line $LINENO"; return 1; }
  check wait_for 30 eval '[[ "$(machines links.0.attached)" == True ]]' || { echo "machine_remote_web: the app didn't link to vm again"; return 1; }
  check wait_for 15 eval 'web text | grep -q "after vm came back"' || { echo "machine_remote_web: the restored web pane didn't load vm's dev server again"; web url; web text; return 1; }
  echo "after the restart" >"$worktree/message.txt"
  check wait_for 10 eval 'web text | grep -q "after the restart"' || { echo "machine_remote_web: hot reload after the app restarted"; web text; return 1; }
}

remote_workspace_repo() {
  mkdir -p "$1/docs" "$1/src" "$1/site/img" && git -C "$1" init -q -b main || return 1
  printf '# Spec\n\nThe keeper hands terminals over.\n' >"$1/docs/spec.md"
  printf 'fn main() {\n    println!("work");\n}\n' >"$1/src/main.rs"
  printf '<!doctype html><html><head><link rel="stylesheet" href="style.css"></head><body><p id="p">hello html</p><img src="img/dot.png"><script src="app.js"></script></body></html>\n' >"$1/site/index.html"
  printf 'p { color: rgb(255, 59, 48); }\n' >"$1/site/style.css"
  printf 'document.body.dataset.ran = "yes";\n' >"$1/site/app.js"
  python3 - "$1/site/img/dot.png" <<'PY'
import struct, sys, zlib
chunk = lambda kind, data: struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
rows = b"".join(b"\0" + b"\xff\x3b\x30" * 8 for _ in range(8))
open(sys.argv[1], "wb").write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 8, 8, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))
PY
  git -C "$1" add -A && git -C "$1" -c user.email=e@e -c user.name=e commit -q -m first && git -C "$1" remote add origin "$2"
}

remote_workspace_set() {
  local run="$1" at="$2" tag="$3" agent="$4" shots="$5" got id
  ask() { raw "{\"id\":1,\"cmd\":\"debug.$1\",\"args\":{\"pane\":\"$2$at\"${3:-}}}"; }
  listed() { $run workspace list --json | python3 -c 'import json, sys; ps = [p for p in json.load(sys.stdin)["panes"] if p.get("name") == sys.argv[1]]; print(ps[0].get(sys.argv[2]) if ps else "")' "$1" "$2"; }
  printf '# Spec\n\nThe keeper hands terminals over. Changed.\n' >docs/spec.md
  id="$($run open md docs/spec.md --tab --name "spec-$tag" --json | field pane.id)"
  wait_for 10 eval 'ask md "$id" | field text | grep -q "Changed"' && echo "open md: shown" || echo "open md: not shown"
  id="$($run open code src/main.rs --tab --name "code-$tag" --json | field pane.id)"
  wait_for 10 eval 'ask code "$id" | field text | grep -qF "println!(\"work\")"' && echo "open code: shown" || echo "open code: not shown"
  id="$($run open diff --merge-base main --tab --name "diff-$tag" --json | field pane.id)"
  wait_for 10 eval '[[ "$(ask diff "$id" | field files)" == *spec.md* ]]' && echo "open diff: shown" || echo "open diff: not shown"
  id="$($run open web site/index.html --tab --name "page-$tag" --json | field pane.id)"
  wait_for 10 eval 'ask web "$id" | field text | grep -q "hello html"' && echo "open web FILE: shown" || echo "open web FILE: not shown: $(ask web "$id" | field notice)"
  wait_for 5 eval '[[ "$(ask web "$id" ",\"js\":\"JSON.stringify([getComputedStyle(document.getElementById(\\\"p\\\")).color, document.images[0].naturalWidth, document.body.dataset.ran])\"" | field value)" == *"255, 59, 48"*8*yes* ]]' && echo "open web FILE: its CSS, image and script loaded" || echo "open web FILE: $(ask web "$id" ",\"js\":\"JSON.stringify([getComputedStyle(document.getElementById(\\\"p\\\")).color, document.images[0].naturalWidth, document.body.dataset.ran])\"" | field value)"
  [[ "$(ask web "$id" ",\"js\":\"(function(){try{var x=new XMLHttpRequest();x.open('GET','../docs/spec.md',false);x.send();return x.responseText.indexOf('keeper')>=0?'read':'refused'}catch(e){return 'refused'}})()\"" | field value)" == '"refused"' ]] && echo "open web FILE: a file outside its folder is refused" || echo "open web FILE: read a file outside its folder"
  [[ "$(listed "page-$tag" url)" == "file://$PWD/site/index.html" ]] && echo "open web FILE: the daemon keeps the file's URL" || echo "open web FILE: the daemon has $(listed "page-$tag" url)"
  $run markup "spec-$tag" | grep -qF "comments on in" && echo "markup: on" || echo "markup: refused"
  $run markup "page-$tag" | grep -qF "comments on in" && wait_for 5 eval '[[ "$(ask web "$id" | field markup) $(ask web "$id" | field agent)" == "True $agent$at" ]]' && echo "markup FILE.html: on, to the agent" || echo "markup FILE.html: $(ask web "$id" | field markup) $(ask web "$id" | field agent)"
  $run comment src/main.rs:2 "The print." >/dev/null && echo "comment: placed" || echo "comment: $($run comment src/main.rs:2 "The print." 2>&1)"
  [[ "$($run focus "spec-$tag" --json | field front)" != None ]] && echo "focus: brought forward" || echo "focus: nothing brought forward"
  $run zoom "spec-$tag" >/dev/null && [[ "$($run workspace list --json | field workspaces.0.zoomed)" == "spec-$tag" ]] && echo "zoom: zoomed" || echo "zoom: $($run workspace list --json | field workspaces.0.zoomed)"
  $run zoom "spec-$tag" >/dev/null
  got="$($run screenshot "spec-$tag" -o "$shots/$tag.png" 2>&1)"
  [[ "$got" == *"$shots/$tag.png"* && "$(head -c 4 "$shots/$tag.png" | tail -c 3)" == PNG ]] && echo "screenshot: written where the agent asked" || echo "screenshot: $got"
  $run screenshot "spec-$tag" -o "$shots/$tag.png" >/dev/null 2>&1 && echo "screenshot: replaced a file without --force" || echo "screenshot: refused over a file"
  $run toast "toast from $tag" >/dev/null
  wait_for 5 eval 'raw "{\"id\":1,\"cmd\":\"debug.toasts\"}" | grep -qF "toast from $tag"' && echo "toast: shown where the workspace is" || echo "toast: not shown where the workspace is"
  $run read "$agent" >/dev/null && echo "read: ok" || echo "read: failed"
  $run close "page-$tag" >/dev/null && [[ -z "$(listed "page-$tag" id)" ]] && echo "close: closed" || echo "close: still open"
  $run workspace list --json | python3 -c 'import json, sys; w = json.load(sys.stdin)["workspaces"][0]; print("workspace list:", " ".join(t["title"].replace(sys.argv[1], "TAG") for t in w["tabs"]))' "$tag"
}

scenario remote_workspace M4
remote_workspace() {
  local vm vm_pid vm_app
  machine_vm remote_workspace || return 1
  local repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/team/work"
  remote_workspace_repo "$repo" https://example.com/team/work.git || { echo "remote_workspace line $LINENO"; return 1; }
  repo="$(cd "$repo" && pwd -P)"
  (cd / && vmk "$repo") >/dev/null || { echo "remote_workspace line $LINENO"; return 1; }
  desk() { raw "{\"id\":1,\"cmd\":\"debug.desk\",\"args\":{\"window\":\"d1\"}}" | field "$1"; }
  check wait_for 10 eval '[[ "$(desk lead)" == term-*@vm ]]' || { echo "remote_workspace: the Desk's planner isn't on vm"; return 1; }
  local planner; planner="$(desk lead)"
  (cd "$repo" && KANNA_TERMINAL="${planner%@vm}" vmk task new "Remote work" "Work") >/dev/null || { echo "remote_workspace line $LINENO"; return 1; }
  local task; task="$(sqlite3 -readonly "$vm/state/kanna.db" "select id from tasks order by rowid limit 1")@vm"
  check wait_for 10 eval '[[ "$(desk shelf)" == "[\"$task\"]" ]]' || { echo "remote_workspace: the Shelf doesn't list vm's task"; return 1; }
  raw '{"id":1,"cmd":"debug.click","args":{"shelf":"'"$task"'","window":"d1"}}' >/dev/null
  check wait_for 10 eval '[[ "$(desk tasks.0.title)" == "Remote work" && "$(desk tasks.0.task)" == term-* ]]' || { echo "remote_workspace: picking vm's task"; return 1; }
  local ragent; ragent="$(desk tasks.0.task)"
  raw '{"id":1,"cmd":"debug.click","args":{"task":"'"$ragent"'","window":"d1"}}' >/dev/null
  check wait_for 5 eval '[[ "$(desk window.dock.pane)" == "$ragent" ]]' || { echo "remote_workspace: activating vm's task"; return 1; }
  ragent="${ragent%@vm}"
  local rwork="$repo/.kanna-worktrees/${task%@vm}"
  check wait_for 10 test -f "$rwork/site/index.html" || { echo "remote_workspace: no worktree on vm"; return 1; }

  KANNA_SOCKET="$vm/kanna.sock" KANNA_STATE_DIR="$vm/state" "$app" --bg >>"$out/app-vm.log" 2>&1 &
  vm_app=$!
  check wait_for 20 eval '[[ "$(vraw "{\"id\":1,\"cmd\":\"debug.app\"}" | field pid)" == "$vm_app" ]]' || { echo "remote_workspace: vm's own app didn't attach beside this Mac's"; return 1; }

  local here; here="$(e2e_repo work)" || { echo "remote_workspace line $LINENO"; return 1; }
  rm -rf "$here" && remote_workspace_repo "$here" https://example.com/local/work.git && here="$(cd "$here" && pwd -P)" || { echo "remote_workspace line $LINENO"; return 1; }
  local lt; lt="$(cd "$here" && kanna --json task new "Local work" --agent 'exec $SHELL #' | field task.id)" || { echo "remote_workspace line $LINENO"; return 1; }
  kanna task pick "$lt" >/dev/null && kanna task activate "$lt" >/dev/null || { echo "remote_workspace line $LINENO"; return 1; }
  check wait_for 10 eval '[[ "$(pane "Local work" id)" == term-* ]]' || { echo "remote_workspace: the local task has no agent"; return 1; }
  local lagent; lagent="$(pane "Local work" id)"
  local lwork="$here/.kanna-worktrees/$lt"
  check wait_for 10 test -f "$lwork/site/index.html" || { echo "remote_workspace: no local worktree"; return 1; }

  lk() { KANNA_TERMINAL="$lagent" kanna "$@"; }
  rk() { KANNA_TERMINAL="$ragent" vmk "$@"; }
  local shots="$KANNA_STATE_DIR/shots"; mkdir -p "$shots"
  (cd "$lwork" && remote_workspace_set lk "" local "$lagent" "$shots") >"$out/remote_workspace-local.txt" 2>&1
  (cd "$rwork" && remote_workspace_set rk @vm remote "$ragent" "$vm") >"$out/remote_workspace-remote.txt" 2>&1
  diff -u <(sed 's/local/TAG/g' "$out/remote_workspace-local.txt") <(sed 's/remote/TAG/g' "$out/remote_workspace-remote.txt") || { echo "remote_workspace: the agent's commands differ on another machine's app ($out/remote_workspace-*.txt)"; return 1; }
  diff -u - "$out/remote_workspace-local.txt" <<'WANT' || { echo "remote_workspace: the set on this Mac isn't what an agent gets ($out/remote_workspace-local.txt)"; return 1; }
open md: shown
open code: shown
open diff: shown
open web FILE: shown
open web FILE: its CSS, image and script loaded
open web FILE: a file outside its folder is refused
open web FILE: the daemon keeps the file's URL
markup: on
markup FILE.html: on, to the agent
comment: placed
focus: brought forward
zoom: zoomed
screenshot: written where the agent asked
screenshot: refused over a file
toast: shown where the workspace is
read: ok
close: closed
workspace list: spec-TAG code-TAG diff-TAG main.rs
WANT
  check test -z "$(vraw '{"id":1,"cmd":"debug.toasts"}' | python3 -c 'import json, sys; print(" ".join(t["title"] for t in json.load(sys.stdin)["toasts"]))')" || { echo "remote_workspace: a toast from vm's task reached vm's own app"; return 1; }

  stop_pid "$vm_app"
  check wait_for 5 eval '[[ "$(vraw "{\"id\":1,\"cmd\":\"debug.app\"}" | field error.code)" == no_app ]]' || { echo "remote_workspace: vm's app didn't go"; return 1; }
  local again; again="$(cd "$rwork" && rk screenshot spec-remote -o "$vm/again.png" 2>&1)"
  [[ "$again" == *"$vm/again.png"* ]] || { echo "remote_workspace: with vm's own app gone, the screenshot went nowhere: $again"; return 1; }
  rk task stop >/dev/null 2>&1
  raw '{"id":1,"cmd":"debug.click","args":{"deskView":"d1"}}' >/dev/null
  local hidden; hidden="$(cd "$rwork" && rk screenshot spec-remote -o "$vm/hidden.png" --json 2>&1)"
  [[ "$(field hidden <<<"$hidden")" == True && "$(head -c 4 "$vm/hidden.png" | tail -c 3)" == PNG ]] || { echo "remote_workspace: a parked pane wasn't drawn off screen: $hidden"; return 1; }
}

scenario planner_moves M4
planner_moves() {
  local claude="${KANNA_E2E_CLAUDE:-$(command -v claude)}" codex="${KANNA_E2E_CODEX:-$(command -v codex)}"
  [[ -x "$claude" ]] || { echo "planner_moves: claude isn't installed (or set KANNA_E2E_CLAUDE)"; return 1; }
  [[ -x "$codex" ]] || { echo "planner_moves: codex isn't installed (or set KANNA_E2E_CODEX)"; return 1; }
  unset CODEX_HOME CLAUDE_CONFIG_DIR
  local vm vm_pid agents="$KANNA_STATE_DIR/agents" harness="$repo_root/tools/agent-harness" vm_home agent real home side
  vm_home="$(mktemp -d "$KANNA_STATE_DIR/vm-home.XXXX")" && mkdir -p "$agents" "$vm_home/.kanna-v4" && cp "$KANNA_AGENTS_HOME/.kanna-v4/config.json" "$vm_home/.kanna-v4/" || { echo "planner_moves line $LINENO"; return 1; }
  vm_home="$(cd "$vm_home" && pwd -P)"
  python3 -I "$harness/mock_server.py" --log "$agents/mock.jsonl" >"$agents/port" 2>"$agents/mock.log" &
  check wait_for 10 eval '[[ -s "$agents/port" ]]' || { echo "planner_moves: the mock model didn't start"; return 1; }
  for side in mbp vm; do
    [[ $side == mbp ]] && home="$(cd "$KANNA_AGENTS_HOME" && pwd -P)" || home="$vm_home"
    for agent in claude codex; do
      [[ $agent == claude ]] && real="$claude" || real="$codex"
      python3 -I "$harness/isolate.py" --agent $agent --real "$real" --home "$home" --port "$(cat "$agents/port")" --trust "$home/.kanna-v4/repos/team/claude-notes" --trust "$home/.kanna-v4/repos/team/codex-notes" --out "$agents/$side/$agent" || { echo "planner_moves line $LINENO"; return 1; }
    done
  done
  export KANNA_PLANNING_AGENTS="$agents/mbp/claude $agents/mbp/codex"
  machine_paired_vm planner_moves "$vm_home" "$agents/vm/claude $agents/vm/codex" || return 1
  asked() { python3 -c 'import json, sys
lines = [json.loads(l) for l in open(sys.argv[1])]
print(sum(1 for l in lines if l.get("turn") and l["path"].startswith(sys.argv[2]) and sys.argv[3] in l["prompt"] and all(any(w in h for h in l["history"]) for w in sys.argv[4:])))' "$agents/mock.jsonl" "$@"; }
  lead() { python3 -c 'import json, sys
reply = json.load(sys.stdin)
planners = [w["dock"]["pane"] for w in reply["workspaces"] if "planner" in w["where"]]
print(next((p["id"] + " " + (p.get("status") or "none") for p in reply["panes"] if p["id"] in planners and p["cwd"] == sys.argv[1]), " none"))' "$1"; }
  here_lead() { raw '{"id":1,"cmd":"list","args":{}}' | lead "$here"; }
  there_lead() { vraw '{"id":1,"cmd":"list","args":{}}' | lead "$there"; }
  local role="You are the Kanna planning agent." here there path pane state said
  for agent in claude codex; do
    [[ $agent == claude ]] && path=/v1/messages || path=/v1/responses
    here="$KANNA_AGENTS_HOME/.kanna-v4/repos/team/$agent-notes" there="$vm_home/.kanna-v4/repos/team/$agent-notes"
    mkdir -p "$here/.kanna" && git -C "$here" init -q -b main && printf '{"version": 1, "planning": {"agent": "%s"}}\n' "$agent" >"$here/.kanna/config.json" && git -C "$here" add -A && git -C "$here" -c user.email=e@e -c user.name=e commit -q -m first && git -C "$here" remote add origin "https://example.com/team/$agent-notes.git" || { echo "planner_moves line $LINENO"; return 1; }
    here="$(cd "$here" && pwd -P)"
    raw "{\"id\":1,\"cmd\":\"tasks\",\"args\":{\"action\":\"plan\",\"app\":\"daemon\",\"folder\":\"$here\",\"script\":\"${bin%/Helpers}/Resources/planner.sh\"}}" >/dev/null || { echo "planner_moves line $LINENO"; return 1; }
    check wait_for 60 eval '[[ "$(asked "$path" "$role")" == 1 ]]' || { echo "planner_moves: $agent wasn't told it's the planning agent"; read -r pane state <<<"$(here_lead)"; kanna read "$pane"; return 1; }
    check wait_for 30 eval '[[ "$(here_lead)" == *" idle" ]]' || { echo "planner_moves: $agent isn't idle: $(here_lead)"; return 1; }
    read -r pane state <<<"$(here_lead)"
    kanna send "$pane" "NOTE_HERE $agent" >/dev/null && check wait_for 60 eval '[[ "$(asked "$path" "NOTE_HERE $agent" "$role")" -ge 1 ]]' || { echo "planner_moves: $agent didn't take the note"; kanna read "$pane"; return 1; }
    sleep 3
    said="$(KANNA_TERMINAL="$pane" kanna planner move vm)" && [[ "$said" == *"Moving to vm when this turn ends"*"clones it"* ]] || { echo "planner_moves: $agent: $said"; return 1; }
    check wait_for 90 eval '[[ "$(asked "$path" "now, moved from mbp" "$role" "NOTE_HERE $agent")" == 1 ]]' || { echo "planner_moves: $agent on vm wasn't told it moved, in the same conversation"; tail -5 "$out/daemon.log" "$out/daemon-vm.log"; vmk read "$(there_lead | cut -d' ' -f1)"; return 1; }
    check wait_for 30 eval '[[ "$(there_lead)" == *" idle" ]]' || { echo "planner_moves: $agent on vm isn't idle: $(there_lead)"; return 1; }
    (cd "$here" && kanna task send planner "SENT_LATE $agent") >/dev/null || { echo "planner_moves line $LINENO"; return 1; }
    check wait_for 60 eval '[[ "$(asked "$path" "SENT_LATE $agent" "$role" "NOTE_HERE $agent")" -ge 1 ]]' || { echo "planner_moves: a message left on mbp didn't reach $agent on vm"; (cd "$here" && kanna task messages); return 1; }
    check wait_for 30 eval '[[ "$(there_lead)" == *" idle" ]]' || { echo "planner_moves: $agent on vm isn't idle: $(there_lead)"; return 1; }
    sleep 3
    (cd "$here" && kanna planner move --back) >/dev/null || { echo "planner_moves line $LINENO"; return 1; }
    check wait_for 90 eval '[[ "$(asked "$path" "now, moved from vm" "$role" "NOTE_HERE $agent" "SENT_LATE $agent")" == 1 ]]' || { echo "planner_moves: $agent didn't come back with what was said on both"; tail -5 "$out/daemon.log" "$out/daemon-vm.log"; return 1; }
    [[ "$(asked "$path" "$role")" == 1 ]] || { echo "planner_moves: $agent was told it's the planner again"; return 1; }
    check wait_for 20 eval '[[ "$(there_lead)" == " none" ]]' || { echo "planner_moves: a planner is still on vm: $(there_lead)"; return 1; }
  done
  stop_tied "$agents" "$KANNA_AGENTS_HOME/.codex" "$vm_home"
}

scenario machine_picked_docs M4
machine_picked_docs() {
  local vm vm_pid vm_app
  machine_vm machine_picked_docs || return 1
  local repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/team/picked"
  remote_workspace_repo "$repo" https://example.com/team/picked.git || { echo "machine_picked_docs line $LINENO"; return 1; }
  cp "$repo/site/img/dot.png" "$repo/docs/dot.png"
  printf '# Spec\n\nThe keeper hands terminals over.\n\n![the dot](dot.png)\n' >"$repo/docs/spec.md"
  git -C "$repo" add -A && git -C "$repo" -c user.email=e@e -c user.name=e commit -q -m docs || { echo "machine_picked_docs line $LINENO"; return 1; }
  repo="$(cd "$repo" && pwd -P)"
  KANNA_SOCKET="$vm/kanna.sock" KANNA_STATE_DIR="$vm/state" "$app" --bg >>"$out/app-vm.log" 2>&1 &
  vm_app=$!
  check wait_for 20 eval '[[ "$(vraw "{\"id\":1,\"cmd\":\"debug.app\"}" | field pid)" == "$vm_app" ]]' || { echo "machine_picked_docs: vm's own app didn't attach"; return 1; }
  (cd / && kanna "$repo") >/dev/null || { echo "machine_picked_docs line $LINENO"; return 1; }
  desk() { raw "{\"id\":1,\"cmd\":\"debug.desk\",\"args\":{\"window\":\"d1\"}}" | field "$1"; }
  where() { vmk workspace list --all --json | python3 -c 'import json, sys; print(json.dumps([w["where"] for w in json.load(sys.stdin)["workspaces"] if sys.argv[1] in w["panes"]][0]))' "$1"; }
  vpane() { vmk workspace list --all --json | python3 -c 'import json, sys; print([p["id"] for p in json.load(sys.stdin)["panes"] if p.get("name") == sys.argv[1]][0])' "$1"; }
  see() { raw "{\"id\":1,\"cmd\":\"debug.$1\",\"args\":{\"pane\":\"$2@vm\"}}"; }

  sent() { vmk machine list --json | python3 -c 'import json, sys
print(sum(t["relayed"] + t["direct"] for p in json.load(sys.stdin)["peers"] if not p.get("me") for k, t in p["traffic"]["kinds"].items() if k == "app"))'; }

  local task agent worktree doc code diff page route at before after
  for route in direct shelved; do
    task="$(cd "$repo" && vmk --json task new "Picked $route" --agent 'exec $SHELL #' | field task.id)" || { echo "machine_picked_docs line $LINENO"; return 1; }
    vmk task pick "$task" >/dev/null || { echo "machine_picked_docs: vm couldn't pick $route"; return 1; }
    check wait_for 10 eval '[[ "$(vpane "Picked $route")" == term-* ]]' || { echo "machine_picked_docs: no agent on vm ($route)"; return 1; }
    agent="$(vpane "Picked $route")"
    worktree="$repo/.kanna-worktrees/$task"
    check wait_for 10 test -f "$worktree/docs/spec.md" || { echo "machine_picked_docs: no worktree ($route)"; return 1; }
    [[ "$(where "$agent")" == '"desk"' ]] || { echo "machine_picked_docs: $route isn't on the Desk: $(where "$agent")"; return 1; }
    pv() { (cd "$worktree" && KANNA_TERMINAL="$agent" vmk "$@"); }
    printf 'changed\n' >"$worktree/notes.txt"
    doc="$(pv open md docs/spec.md --tab --json | field pane.id)" || { echo "machine_picked_docs line $LINENO"; return 1; }
    code="$(pv open code src/main.rs --tab --json | field pane.id)" || { echo "machine_picked_docs line $LINENO"; return 1; }
    diff="$(pv open diff --tab --json | field pane.id)" || { echo "machine_picked_docs line $LINENO"; return 1; }
    page="$(pv open web site/index.html --tab --json | field pane.id)" || { echo "machine_picked_docs line $LINENO"; return 1; }
    pv focus "$doc" >/dev/null
    sleep 1
    [[ "$route" == direct ]] || vmk task shelve "$task" >/dev/null || { echo "machine_picked_docs: shelving on vm"; return 1; }
    (cd "$repo" && kanna task pick "$task") || { echo "machine_picked_docs: this Mac couldn't pick vm's task ($route)"; return 1; }
    check wait_for 10 eval '[[ "$(where "$agent")" == "\"desk\"" ]]' || { echo "machine_picked_docs: $route isn't on the Desk: $(where "$agent")"; return 1; }
    raw '{"id":1,"cmd":"debug.click","args":{"task":"'"$agent@vm"'","window":"d1"}}' >/dev/null
    check wait_for 10 eval '[[ "$(desk window.dock.pane)" == "$agent@vm" ]]' || { echo "machine_picked_docs: showing vm's task ($route)"; return 1; }
    check wait_for 10 eval 'see md "$doc" | field text | grep -q "The keeper hands terminals over"' || { echo "machine_picked_docs: vm's doc, opened before the pick, doesn't show ($route)"; see md "$doc"; (cd "$worktree" && KANNA_TERMINAL="$agent" vmk screenshot "$doc" -o "$vm/$route.png"); snap d1 "machine_picked_docs-$route" ; return 1; }
    check wait_for 10 eval 'see md "$doc" | field text | grep -qF "[image]"' || { echo "machine_picked_docs: the doc's image ($route)"; see md "$doc"; return 1; }
    check wait_for 10 eval 'see code "$code" | field text | grep -qF "println!(\"work\")"' || { echo "machine_picked_docs: vm's code ($route)"; return 1; }
    check wait_for 10 eval '[[ "$(see diff "$diff" | field files)" == *notes.txt* ]]' || { echo "machine_picked_docs: vm's diff ($route)"; return 1; }
    check wait_for 10 eval 'see web "$page" | field text | grep -q "hello html"' || { echo "machine_picked_docs: vm's page ($route)"; return 1; }
    printf '# Spec\n\nEdited by the agent. SENDME back.\n\n![the dot](dot.png)\n' >"$worktree/docs/spec.md"
    check wait_for 5 eval 'see md "$doc" | field text | grep -q "Edited by the agent"' || { echo "machine_picked_docs: the agent's edit didn't show ($route)"; see md "$doc"; return 1; }
    pv markup "$doc" | grep -qF "comments on in" || { echo "machine_picked_docs: markup on vm's doc ($route)"; return 1; }
    check wait_for 5 eval '[[ "$(see md "$doc" | field markup) $(see md "$doc" | field agent)" == "True $agent@vm" ]]' || { echo "machine_picked_docs: the doc's comments and agent ($route)"; see md "$doc"; return 1; }
    at="$(see md "$doc" | field text | python3 -c 'import sys; print(sys.stdin.read().index("SENDME"))')"
    raw '{"id":1,"cmd":"debug.md","args":{"pane":"'"$doc@vm"'","select":['"$at"',6]}}' >/dev/null
    key cmd+return
    check wait_for 2 eval '[[ "$(see md "$doc" | field box)" == new ]]' || { echo "machine_picked_docs: no comment box ($route)"; see md "$doc"; return 1; }
    raw '{"id":1,"cmd":"debug.type","args":{"focused":true,"text":"Please fix"}}' >/dev/null
    key cmd+return
    check wait_for 5 eval '[[ "$(see md "$doc" | field threads.0.status)" == sent ]]' || { echo "machine_picked_docs: the comment wasn't sent ($route)"; see md "$doc"; return 1; }
    pv markup reply c1 --doc "$worktree/docs/spec.md" "Fixed on vm." >/dev/null || { echo "machine_picked_docs line $LINENO"; return 1; }
    check wait_for 5 eval 'see md "$doc" | field threads.0.messages | grep -q "Fixed on vm\|^2$"' || { echo "machine_picked_docs: vm's reply didn't show ($route)"; see md "$doc" | field threads; return 1; }
    sleep 6; before="$(sent)"; sleep 11; after="$(sent)"
    echo "machine_picked_docs: the app's link carried $((after - before)) bytes in 11 idle seconds ($route)"
    check test "$before" -gt 0 || { echo "machine_picked_docs: vm counts nothing for the app"; return 1; }
    check test $((after - before)) -lt 30000 || { echo "machine_picked_docs: an idle task's docs send ($route)"; return 1; }
    snap d1 "machine_picked_docs-$route" >/dev/null
  done
}

scenario merge_queue_machines M4
merge_queue_machines() {
  local me=merge_queue_machines vm vm_pid
  local fake="$KANNA_STATE_DIR/agents" vmhome="$KANNA_STATE_DIR/vm-home" bare="$KANNA_STATE_DIR/origin.git" seed="$KANNA_STATE_DIR/seed" go="$KANNA_STATE_DIR/go"
  local repo="$KANNA_AGENTS_HOME/.kanna-v4/repos/local/q" theirs="$vmhome/.kanna-v4/repos/local/q"
  mkdir -p "$fake/bin" && ln -s "$repo_root/tools/mock-agent/mock-agent" "$fake/bin/claude"
  printf '#!/bin/sh\nKANNA_AGENTS_HOME=%s exec %s "$@"\n' "$KANNA_AGENTS_HOME" "$fake/bin/claude" >"$fake/claude" && chmod +x "$fake/claude"
  mkdir -p "$vmhome/.kanna-v4" && printf '{"version": 1, "shelf": {"runners": 2}}\n' >"$vmhome/.kanna-v4/config.json"
  git init -q --bare -b main "$bare" && mkdir -p "$seed/.kanna/pipelines" && git -C "$seed" init -q -b main || { echo "$me line $LINENO"; return 1; }
  git -C "$seed" config user.email e@e && git -C "$seed" config user.name e
  printf 'target/\n.kanna/tmp/\n' >"$seed/.gitignore"
  printf '{"version": 1, "tasks": {"timeout": 5}}\n' >"$seed/.kanna/config.json"
  printf 'echo "testing in $(pwd) at $KANNA_MERGE_HEAD" >>"%s"\nuntil [ -e "%s" ]; do sleep 0.2; done\necho "test result: ok."\n' "$KANNA_STATE_DIR/tested" "$go" >"$seed/test.sh"
  printf 'lands = on mbp\nmerge = run git merge --no-ff -m "$KANNA_MERGE_MESSAGE" "$KANNA_MERGE_HEAD" label "merging"\ntest = run sh test.sh on vm, here label "testing"\nmerge -[pass]-> test\ntest -[pass]-> done\n' >"$seed/.kanna/pipelines/merge-queue.kojo"
  git -C "$seed" add -A && git -C "$seed" commit -qm first && git -C "$seed" push -q "$bare" main || { echo "$me line $LINENO"; return 1; }
  local r
  for r in "$repo" "$theirs"; do
    mkdir -p "$(dirname "$r")" && git clone -q "$bare" "$r" && git -C "$r" config user.email e@e && git -C "$r" config user.name e && git -C "$r" remote set-head origin main || { echo "$me line $LINENO"; return 1; }
  done
  repo="$(cd "$repo" && pwd -P)"; theirs="$(cd "$theirs" && pwd -P)"
  export KANNA_LINK_PATH=relay
  machine_paired_vm "$me" "$vmhome" || return 1
  (cd "$theirs" && vmk task new "From vm" "say hi" --agent "$fake/claude") >/dev/null || { echo "$me line $LINENO"; return 1; }
  local task; task="$(sqlite3 -readonly "$vm/state/kanna.db" "select id from tasks order by rowid limit 1")"
  vmk task start "$task" >/dev/null 2>&1 || true
  local worktree="$theirs/.kanna-worktrees/$task"
  check wait_for 60 test -e "$worktree/test.sh" || { echo "$me: vm's task didn't start"; tail -20 "$out/daemon-vm.log"; return 1; }
  (cd "$worktree" && echo vm >vm.txt && git add -A && git commit -qm "from vm") || { echo "$me line $LINENO"; return 1; }
  local said; said="$(cd "$theirs" && vmk task merge "$task" -m "work from vm" 2>&1)" || { echo "$me: kanna task merge on vm failed: $said"; return 1; }
  [[ "$said" == *"joins the merge queue on mbp"* ]] || { echo "$me: vm's merge didn't join mbp's queue: $said"; return 1; }
  state_on_mbp() { sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select state from merge_queue where task = '$task' order by queued_at desc limit 1"; }
  check wait_for 60 eval '[[ "$(state_on_mbp)" == testing ]]' || { echo "$me: the entry didn't reach mbp's queue and start testing: $(state_on_mbp)"; tail -30 "$out/daemon.log" "$out/daemon-vm.log"; return 1; }
  view_of() { "$1" "{\"id\":1,\"cmd\":\"queue\",\"args\":{\"action\":\"list\",\"repo\":\"$2\",\"recent\":8}}" | python3 -c 'import json, sys
v = json.load(sys.stdin)["view"]
rows = [r for g in v["groups"] for r in g["rows"]]
print(v["live"], len(rows), " ".join("%s:%s:%s:%s" % (r["task"], r["state"], r["lands"], r["from"]) for r in rows))'; }
  local expected="1 1 $task:testing:mbp:vm"
  check wait_for 20 eval '[[ "$(view_of raw "$repo")" == "$expected" && "$(view_of vraw "$theirs")" == "$expected" ]]' || { echo "$me: the two machines don't show the same entry and count: mbp: $(view_of raw "$repo") · vm: $(view_of vraw "$theirs")"; return 1; }
  local head; head="$(git -C "$worktree" rev-parse HEAD)"
  check wait_for 30 eval 'grep -q "testing in .*/vm-home/.* at $head" "$KANNA_STATE_DIR/tested"' || { echo "$me: the test stage placed on vm didn't run there with the merge's variables"; cat "$KANNA_STATE_DIR/tested"; tail -20 "$out/daemon.log" "$out/daemon-vm.log"; return 1; }
  touch "$go"
  check wait_for 60 eval '[[ "$(state_on_mbp)" == landed ]]' || { echo "$me: vm's task didn't land on mbp: $(state_on_mbp)"; tail -30 "$out/daemon.log"; return 1; }
  check git -C "$bare" cat-file -e main:vm.txt || { echo "$me: origin's main lacks vm's work"; git -C "$bare" log --oneline main; return 1; }
  grep -q "$task pushed .* to origin as refs/kanna/queue/$task" "$out/daemon-vm.log" || { echo "$me: vm's branch didn't go to mbp through origin"; return 1; }
  check wait_for 20 eval '! git -C "$bare" show-ref --quiet "refs/kanna/queue/$task"' || { echo "$me: the landed entry's ref is still on origin"; git -C "$bare" show-ref; return 1; }
  [[ "$(git -C "$bare" log -1 --format=%s main)" == "Merge branch '$task': work from vm" ]] || { echo "$me: the merge commit's message: $(git -C "$bare" log -1 --format=%s main)"; return 1; }
  check wait_for 30 eval 'vmk task list "$task" --include-done | grep -q "is done"' || { echo "$me: vm's task isn't Done after landing on mbp"; vmk task list "$task" --include-done; tail -20 "$out/daemon-vm.log"; return 1; }
  check wait_for 20 eval '[[ "$(view_of raw "$repo")" == "0 0 " && "$(view_of vraw "$theirs")" == "0 0 " ]]' || { echo "$me: the landed entry is still counted: mbp: $(view_of raw "$repo") · vm: $(view_of vraw "$theirs")"; return 1; }

  check wait_for 30 eval 'git -C "$theirs" cat-file -e origin/main:vm.txt' || { echo "$me: vm's origin/main lacks the merge mbp landed"; tail -20 "$out/daemon-vm.log"; return 1; }
  check wait_for 30 eval '[[ ! -e "$worktree" ]] && ! git -C "$theirs" show-ref --quiet "refs/heads/$task"' || { echo "$me: vm kept the worktree or branch of the task mbp merged"; git -C "$theirs" worktree list; tail -20 "$out/daemon-vm.log"; return 1; }

  rm "$go"
  (cd "$theirs" && vmk task new "Taken out" "say hi" --agent "$fake/claude") >/dev/null || { echo "$me line $LINENO"; return 1; }
  local second; second="$(sqlite3 -readonly "$vm/state/kanna.db" "select id from tasks where id != '$task' order by rowid limit 1")"
  vmk task start "$second" >/dev/null 2>&1 || true
  check wait_for 60 test -e "$theirs/.kanna-worktrees/$second/test.sh" || { echo "$me: vm's second task didn't start"; return 1; }
  (cd "$theirs/.kanna-worktrees/$second" && echo two >two.txt && git add -A && git commit -qm two) || { echo "$me line $LINENO"; return 1; }
  chmod -R a-w "$bare/refs"
  (cd "$theirs" && vmk task merge "$second" -m "taken out") >/dev/null || { echo "$me: the second merge on vm failed"; return 1; }
  second_on_mbp() { sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select state from merge_queue where task = '$second' order by queued_at desc limit 1"; }
  check wait_for 60 eval '[[ "$(second_on_mbp)" == testing ]]' || { echo "$me: the second entry didn't start testing on mbp: $(second_on_mbp)"; return 1; }
  chmod -R u+w "$bare/refs"
  grep -q "$second's push to origin failed, so its branch goes over the link" "$out/daemon-vm.log" || { echo "$me: with origin refusing, the branch didn't go over the link"; return 1; }
  away_of() { "$1" "{\"id\":1,\"cmd\":\"queue\",\"args\":{\"action\":\"list\",\"repo\":\"$2\",\"recent\":8}}" | python3 -c 'import json, sys
v = json.load(sys.stdin)["view"]
print(v["live"], " ".join("%s:%s:%d" % (g["machine"], g["away"], len(g["rows"])) for g in v["groups"]))'; }
  local port; port="$(sed -n 's/.*kanna-daemon: endpoint .* on UDP port \([0-9]*\)$/\1/p' "$out/daemon.log" | tail -1)"
  [[ -n "$port" ]] || { echo "$me: mbp's link port isn't in its log"; return 1; }
  stop_daemon
  check wait_for 90 eval '[[ "$(away_of vraw "$theirs")" == "1 mbp:True:1" ]]' || { echo "$me: vm doesn't show mbp offline with its entry and count kept: $(away_of vraw "$theirs")"; return 1; }
  KANNA_MACHINE_PORT="$port" start_daemon || { echo "$me: mbp didn't start again"; return 1; }
  check wait_for 90 eval '[[ "$(away_of vraw "$theirs")" == "1 mbp:False:1" ]]' || { echo "$me: vm doesn't show mbp back: $(away_of vraw "$theirs")"; return 1; }
  said="$(cd "$theirs" && vmk task merge --cancel "$second" 2>&1)" || { echo "$me: take out on vm failed: $said"; return 1; }
  check wait_for 30 eval '[[ "$(second_on_mbp)" == cancelled ]]' || { echo "$me: taking it out on vm didn't take it out on mbp: $(second_on_mbp)"; tail -20 "$out/daemon.log" "$out/daemon-vm.log"; return 1; }
  check wait_for 30 eval '! vmk task list "$second" --json | grep -q "\"queue\": {"' || { echo "$me: vm's task still says it's queued"; vmk task list "$second" --json; return 1; }
  ! git -C "$bare" cat-file -e main:two.txt 2>/dev/null || { echo "$me: the entry taken out landed"; return 1; }

  local lines; lines="$(($(wc -l <"$out/daemon.log")))"
  kill "$vm_pid"; wait_for 10 eval '! kill -0 '"$vm_pid" || { echo "$me: vm's daemon didn't stop"; return 1; }
  check wait_for 90 eval 'tail -n +"$lines" "$out/daemon.log" | grep -q "couldn.t sync the Shelf with vm"' || { echo "$me: mbp didn't see vm go"; return 1; }
  touch "$go"
  (cd "$repo" && kanna task new "On mbp" "say hi" --agent "$fake/claude") >/dev/null || { echo "$me line $LINENO"; return 1; }
  local own; own="$(sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select id from tasks order by rowid limit 1")"
  kanna task start "$own" >/dev/null 2>&1 || true
  check wait_for 60 test -e "$repo/.kanna-worktrees/$own/test.sh" || { echo "$me: mbp's task didn't start"; return 1; }
  (cd "$repo/.kanna-worktrees/$own" && echo mbp >mbp.txt && git add -A && git commit -qm mbp) || { echo "$me line $LINENO"; return 1; }
  (cd "$repo" && kanna task merge "$own" -m "work on mbp") >/dev/null || { echo "$me: the merge on mbp failed"; return 1; }
  own_state() { sqlite3 -readonly "$KANNA_STATE_DIR/kanna.db" "select state from merge_queue where task = '$own' order by queued_at desc limit 1"; }
  check wait_for 60 eval '[[ "$(own_state)" == landed ]]' || { echo "$me: with vm offline, the stage placed on vm, here didn't run here: $(own_state)"; tail -20 "$out/daemon.log"; return 1; }
  check grep -q "testing in $repo/" "$KANNA_STATE_DIR/tested" || { echo "$me: the test didn't run on mbp"; cat "$KANNA_STATE_DIR/tested"; return 1; }
  check git -C "$bare" cat-file -e main:mbp.txt || { echo "$me: origin's main lacks mbp's work"; return 1; }
  KANNA_AGENTS_HOME="$vmhome" KANNA_SOCKET="$vm/kanna.sock" KANNA_STATE_DIR="$vm/state" KANNA_KEEPER="$bin/kanna-keeper" "$bin/kanna-daemon" >>"$out/daemon-vm.log" 2>&1 &
  vm_pid=$!
  check wait_for 10 test -S "$vm/kanna.sock" || { echo "$me: vm's daemon didn't start again"; return 1; }
}
