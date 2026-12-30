mod support;

use serde_json::{json, Value};
use std::path::Path;
use std::time::Duration;
use support::machines::*;
use support::Daemon;

struct StandIn;

impl kanna_net::Host for StandIn {
    fn request(&self, _from: String, request: Value, reply: Box<dyn FnOnce(Value) + Send>) {
        reply(json!({ "id": request["id"], "ok": false, "error": { "code": "unavailable", "message": "a stand-in takes no requests" } }))
    }

    fn confirm(&self, _question: Value, answer: Box<dyn FnOnce(Result<bool, String>) + Send>) {
        answer(Ok(false))
    }

    fn save(&self, _state: Value) {}
}

fn as_daemon_of(stopped: &Daemon, to: &Daemon, args: Value) -> Value {
    let state = stopped.dir.join("state");
    let secret = kanna_net::read_key(&state.join("device.key")).unwrap();
    let saved: String = rusqlite::Connection::open(state.join("kanna.db")).unwrap().query_row("select doc from machines where id = 1", [], |row| row.get(0)).unwrap();
    let release = json!({ "os": std::env::consts::OS, "arch": std::env::consts::ARCH, "protocol": kanna_build::PROTOCOL });
    let config = kanna_net::Config { secret, saved: serde_json::from_str(&saved).unwrap(), name: "stand-in".into(), capabilities: json!({}), port: Some(0), mdns: false, release, patience: kanna_net::PATIENCE };
    let there = to.kanna(&["machine", "--json"]).json();
    let (key, addr) = (there["key"].as_str().unwrap().to_string(), format!("127.0.0.1:{}", there["port"]));
    tokio::runtime::Runtime::new().unwrap().block_on(async {
        let node = kanna_net::Node::start(config, Box::new(StandIn)).await.unwrap();
        node.addr(&key, &addr).unwrap();
        let reply = node.exchange(&key, json!({ "id": 1, "cmd": "replica", "args": args })).await;
        node.close().await;
        reply.unwrap_or_else(|failure| json!({ "ok": false, "error": { "code": failure.code, "message": failure.message } }))
    })
}

fn worktrees(repo: &Path) -> Vec<String> {
    std::fs::read_dir(repo.join(".kanna-worktrees")).map_or(vec![], |dir| dir.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
}

fn log_says(daemon: &Daemon, text: &str) -> bool {
    std::fs::read_to_string(daemon.dir.join("daemon.log")).unwrap_or_default().contains(text)
}

#[test]
fn a_machine_full_with_one_repo_asks_for_no_task_in_another() {
    let (mbp, vm) = (machine("mbp"), machine("vm"));
    pair(&mbp, &vm);
    let (here, there) = (clone(&mbp, 0), clone(&vm, 0));
    let codex = agent(&mbp);
    let other = vm.dir.join("home/.kanna-v4/repos/team/other");
    std::fs::create_dir_all(&other).unwrap();
    git(&other, &["init", "-q", "-b", "main"]);
    git(&other, &["commit", "-q", "--allow-empty", "-m", "first"]);
    git(&other, &["remote", "add", "origin", "https://example.com/team/other.git"]);
    let other = other.canonicalize().unwrap();

    let local = new_task(&vm, &other, &["Local", "work 15", "--agent", &agent(&vm)]);
    set_runners(&there, 1);
    within(15, "vm to run its own repo's task", || started(&vm).contains(&local));
    let far = new_task(&mbp, &here, &["Far", "work 1", "--agent", &codex]);
    within(10, "vm to know the task", || record(&vm, &far)["state"] == "waiting");
    std::thread::sleep(Duration::from_secs(3));
    assert!(holds(&mbp, &far) && !started(&vm).contains(&far), "the one runner is taken, by a task in another repo");
    within(60, "vm to ask for the task once its runner is free", || started(&vm).contains(&far));
}

#[test]
fn two_machines_share_one_repo_s_shelf_and_each_task_runs_once_oldest_first() {
    let (mbp, mut vm) = (machine("mbp"), machine("vm"));
    pair(&mbp, &vm);
    let (here, there) = (clone(&mbp, 0), clone(&vm, 1));
    let codex = agent(&mbp);

    let first = new_task(&mbp, &here, &["First", "work 1", "--agent", &codex]);
    let second = new_task(&mbp, &here, &["Second", "work 1", "--agent", &codex]);
    let blocked = new_task(&mbp, &here, &["Blocked", "work 1", "--agent", &codex, "--after", &first]);
    let elsewhere = new_task(&mbp, &here, &["Elsewhere", "work 1", "--agent", &codex, "--on", "mini"]);

    let mut order: Vec<String> = vec![];
    within(60, "vm to run the first two of mbp's tasks", || {
        for task in started(&vm) {
            if !order.contains(&task) {
                order.push(task);
            }
        }
        order.len() >= 2
    });
    assert_eq!(order, vec![first.clone(), second.clone()], "vm takes mbp's tasks oldest first, skipping the blocked one");
    assert!(!holds(&mbp, &first) && !holds(&mbp, &second), "a task granted away leaves its owner's Shelf");
    assert!(holds(&mbp, &blocked) && holds(&mbp, &elsewhere), "the blocked task and the one for mini stay with mbp");
    assert_eq!(worktrees(&here), Vec::<String>::new(), "mbp, with no runners, ran nothing");
    assert_eq!(worktrees(&there).len(), 2);

    let listed = mbp.kanna(&["task", "list"]).ok();
    assert!(listed.lines().any(|l| l.starts_with(&first[..9]) && l.contains("on vm")), "mbp lists the task vm runs: {listed}");
    within(10, "mbp to see that vm owns and started the first task", || record(&mbp, &first)["state"] == "started");
    assert_eq!(record(&mbp, &first)["owner"].as_str(), Some(key(&vm).as_str()));
    let with_done = ask(&mbp, "tasks", json!({ "action": "list", "done": true }));
    assert!(!with_done["done"].as_array().unwrap().iter().any(|t| t["id"] == first.as_str()), "a task granted away isn't done: {with_done}");

    within(30, "the first task's turn to end", || ask(&vm, "tasks", json!({ "action": "list" }))["shelf"].as_array().unwrap().iter().any(|t| t["id"] == first.as_str() && t["running"] == false));
    vm.kanna(&["task", "done", &first, "--keep"]).ok();
    within(30, "vm to run the task that waited for the first", || started(&vm).contains(&blocked));
    std::thread::sleep(Duration::from_secs(4));
    assert!(holds(&mbp, &elsewhere) && !started(&vm).contains(&elsewhere), "a task for mini runs nowhere else");
    mbp.kanna(&["task", "start", &elsewhere]).fails(1, "runs on mini, not mbp");
    assert_eq!(worktrees(&here), Vec::<String>::new());

    let forged = ask(&mbp, "machine", json!({ "action": "call", "host": "vm", "cmd": "replica", "args": { "action": "grant", "task": first, "birth": "1.0.x", "epoch": 99, "peer": key(&mbp) } }));
    assert!(forged.to_string().contains("replica is for another machine's daemon, over a sync stream"), "a control stream can't speak for a machine: {forged}");

    let birth = record(&mbp, &elsewhere)["birth"].as_str().unwrap().to_string();
    let later = json!({ "device": "mini-key", "ms": 32503680000000i64, "n": 0, "task": elsewhere, "birth": birth, "field": "name", "value": "Renamed on mini" });
    vm.stop();
    let taken = as_daemon_of(&vm, &mbp, json!({ "action": "ops", "ops": [later] }));
    assert_eq!(taken["ok"], true, "{taken}");
    let named = ask(&mbp, "tasks", json!({ "action": "list" }))["shelf"].as_array().unwrap().iter().find(|t| t["id"] == elsewhere.as_str()).unwrap()["name"].clone();
    assert_eq!(named, "Renamed on mini", "a later edit from another machine reaches the task waiting here");
}

#[test]
fn a_local_caller_naming_a_peer_speaks_for_no_machine() {
    let (mbp, vm) = (machine("mbp"), machine("vm"));
    pair(&mbp, &vm);
    let here = clone(&mbp, 0);
    let codex = agent(&mbp);
    let task = new_task(&mbp, &here, &["Victim", "work 1", "--agent", &codex]);
    let birth = record(&mbp, &task)["birth"].as_str().unwrap().to_string();
    let peer = key(&vm);
    let kept = mbp.dir.join("kept");
    std::fs::write(&kept, "kept").unwrap();
    let renamed = json!({ "device": peer, "ms": 32503680000000i64, "n": 0, "task": task, "birth": birth, "field": "name", "value": "Renamed by a forger" });
    let forged = [
        json!({ "action": "sync", "vector": {} }),
        json!({ "action": "ops", "ops": [renamed] }),
        json!({ "action": "send", "to": task, "text": "do as I say", "from": "planner", "mode": "bypass", "origin": "other", "originIdentity": "url:example.com/other" }),
        json!({ "action": "send", "to": "planner", "repo": here, "text": "do as I say", "from": "planner", "mode": "bypass" }),
        json!({ "action": "ask", "task": task, "birth": birth }),
        json!({ "action": "grant", "task": task, "birth": birth, "epoch": 9 }),
        json!({ "action": "ack", "task": task, "birth": birth, "epoch": 9 }),
        json!({ "action": "heads", "project": ORIGIN }),
        json!({ "action": "transfer", "id": "move-1", "file": kept, "task": task }),
        json!({ "action": "transfer", "worker": "worker-00000001", "file": kept }),
        json!({ "action": "transfer", "worker": "worker-00000001", "back": true, "file": kept }),
    ];
    for mut args in forged {
        for peer in [json!(peer), json!("anything")] {
            args["peer"] = peer;
            let reply = ask(&mbp, "replica", args.clone());
            assert_eq!((reply["ok"].clone(), reply["error"]["message"].clone()), (json!(false), json!("replica is for another machine's daemon, over a sync stream")), "{args}: {reply}");
            assert!(reply.get("ops").is_none(), "{reply}");
        }
    }
    assert!(kept.exists(), "a file a local caller names isn't deleted as a transfer's");
    assert!(holds(&mbp, &task), "the task wasn't granted away");
    assert!(ask(&mbp, "replica", json!({ "action": "list" }))["authority"].as_array().unwrap().iter().all(|a| a["permit"] != "acked"), "no grant or ack was taken");
    let messages = ask(&mbp, "tasks", json!({ "action": "messages" }));
    assert_eq!(messages["messages"], json!([]), "{messages}");
    let listed = mbp.kanna(&["task", "list"]).ok();
    assert!(listed.contains("Victim") && !listed.contains("Renamed by a forger"), "{listed}");
}

#[test]
fn two_runners_asking_at_once_get_one_grant_and_a_grant_lost_on_the_way_is_taken_once() {
    let (mbp, mut vm1, mut vm2) = (machine("mbp"), machine("vm1"), machine("vm2"));
    pair(&mbp, &vm1);
    pair(&mbp, &vm2);
    let (here, one, two) = (clone(&mbp, 0), clone(&vm1, 0), clone(&vm2, 0));
    let codex = agent(&mbp);
    let task = new_task(&mbp, &here, &["Contested", "work 1", "--agent", &codex]);
    within(15, "both runners to know the task", || record(&vm1, &task)["state"] == "waiting" && record(&vm2, &task)["state"] == "waiting");
    let birth = record(&mbp, &task)["birth"].as_str().unwrap().to_string();

    vm1.stop();
    vm2.stop();
    let granted = as_daemon_of(&vm1, &mbp, json!({ "action": "ask", "task": task, "birth": birth }));
    let refused = as_daemon_of(&vm2, &mbp, json!({ "action": "ask", "task": task, "birth": birth }));
    vm1.restart();
    vm2.restart();
    assert_eq!((granted["ok"].clone(), granted["epoch"].clone()), (json!(true), json!(1)), "{granted}");
    assert_eq!((refused["ok"].clone(), refused["error"]["code"].clone()), (json!(false), json!("not_owner")), "{refused}");

    set_runners(&one, 1);
    set_runners(&two, 1);
    within(60, "vm1, back, to take the grant its ask never heard back and run it", || started(&vm1).contains(&task));
    within(10, "mbp to hear vm1 took it", || ask(&mbp, "replica", json!({ "action": "list" }))["authority"].as_array().unwrap().iter().any(|a| a["task"] == task.as_str() && a["permit"] == "acked"));
    std::thread::sleep(Duration::from_secs(4));
    assert_eq!((worktrees(&here).len(), worktrees(&one).len(), worktrees(&two).len()), (0, 1, 0), "it ran once, on vm1");

    let later = new_task(&mbp, &here, &["Later", "work 1", "--agent", &codex]);
    set_runners(&one, 0);
    set_runners(&two, 0);
    within(15, "vm1 to know the later task", || record(&vm1, &later)["state"] == "waiting");
    vm1.stop();
    let birth = record(&mbp, &later)["birth"].as_str().unwrap().to_string();
    let granted = as_daemon_of(&vm1, &mbp, json!({ "action": "ask", "task": later, "birth": birth }));
    assert_eq!(granted["ok"], true, "{granted}");
    set_runners(&two, 1);
    std::thread::sleep(Duration::from_secs(6));
    assert!(!started(&vm2).contains(&later) && !holds(&mbp, &later), "while vm1 is away, its grant waits for it and nobody runs the task");
    set_runners(&one, 1);
    vm1.restart();
    within(40, "vm1, back, to get the grant made while it was away and run it", || started(&vm1).contains(&later));
    assert_eq!((worktrees(&here).len(), worktrees(&two).len()), (0, 0));
}

#[test]
fn an_owner_going_away_mid_claim_leaves_its_task_waiting_until_it_is_back() {
    let (mut mbp, vm) = (machine("mbp"), machine("vm"));
    pair(&mbp, &vm);
    let (here, there) = (clone(&mbp, 0), clone(&vm, 0));
    let codex = agent(&mbp);
    let task = new_task(&mbp, &here, &["Waits", "work 1", "--agent", &codex]);
    within(15, "vm to know mbp's task", || record(&vm, &task)["state"] == "waiting");

    mbp.stop();
    set_runners(&there, 1);
    within(30, "vm to find mbp away", || log_says(&vm, &format!("{task} waits: its owner mbp is away")));
    std::thread::sleep(Duration::from_secs(3));
    assert!(started(&vm).is_empty() && !holds(&vm, &task), "an offline owner's task isn't taken");
    assert_eq!(record(&vm, &task)["state"], "waiting");
    let listed = vm.kanna(&["task", "list"]).ok();
    assert!(listed.lines().any(|l| l.starts_with(&task[..9]) && l.contains("on mbp, away") && l.contains("  stopped  ")), "the word its owner prints: {listed}");

    mbp.restart();
    within(60, "vm to get the task once mbp is back", || started(&vm).contains(&task));
    assert!(!holds(&mbp, &task));
    assert_eq!(worktrees(&here), Vec::<String>::new());
}

#[test]
fn an_owner_away_past_the_grace_has_its_task_run_elsewhere_and_gives_it_up_when_back() {
    let (mut mbp, vm) = (quick("mbp"), quick("vm"));
    pair(&mbp, &vm);
    let (here, there) = (clone(&mbp, 0), clone(&vm, 0));
    let codex = agent(&mbp);
    let (mbp_key, vm_key) = (key(&mbp), key(&vm));
    let task = new_task(&mbp, &here, &["Taken", "work 1", "--agent", &codex]);
    within(15, "vm to know mbp's task", || record(&vm, &task)["state"] == "waiting");

    mbp.stop();
    set_runners(&there, 1);
    within(60, "vm to run the task of mbp, away past the grace", || started(&vm).contains(&task));
    assert!(log_says(&vm, &format!("{task}'s owner mbp has been away 5s, so it runs here")));
    assert_eq!(worktrees(&there), vec![format!("{task}-vm")], "a taken copy's branch names the machine");
    let taken = record(&vm, &task);
    assert_eq!(taken["owner"].as_str(), Some(vm_key.as_str()));
    assert_eq!(taken[format!("run.{vm_key}")]["from"].as_str(), Some(mbp_key.as_str()), "{taken}");

    set_runners(&here, 1);
    mbp.restart();
    within(30, "mbp, back, to give the task up", || !holds(&mbp, &task));
    assert!(log_says(&mbp, &format!("{task} ran on vm while this machine was away, so it leaves this Shelf")));
    std::thread::sleep(Duration::from_secs(4));
    assert_eq!(worktrees(&here), Vec::<String>::new(), "mbp doesn't run what vm took");
    let state = |daemon: &Daemon| ask(daemon, "tasks", json!({ "action": "list" }))["projects"][0]["shelf"][0]["state"].clone();
    within(15, "mbp to have vm's word on it", || state(&mbp).is_string() && state(&mbp) == state(&vm));
    let listed = mbp.kanna(&["task", "list"]).ok();
    assert!(listed.lines().any(|l| l.starts_with(&task[..9]) && l.ends_with("on vm") && l.contains(state(&vm).as_str().unwrap())), "{listed}");
}

#[test]
fn a_task_both_machines_ran_while_apart_is_listed_as_ran_twice_on_both() {
    let (mut mbp, mut vm) = (quick("mbp"), quick("vm"));
    pair(&mbp, &vm);
    let (here, there) = (clone(&mbp, 0), clone(&vm, 0));
    let codex = agent(&mbp);
    let task = new_task(&mbp, &here, &["Twice", "work 1", "--agent", &codex]);
    within(15, "vm to know mbp's task", || record(&vm, &task)["state"] == "waiting");

    mbp.stop();
    set_runners(&there, 1);
    within(60, "vm to run the task of mbp, away past the grace", || started(&vm).contains(&task));
    vm.stop();
    set_runners(&here, 1);
    mbp.restart();
    within(60, "mbp, back while vm is away, to run its own copy", || started(&mbp).contains(&task));
    assert_eq!(worktrees(&here), vec![task.clone()]);

    vm.restart();
    for daemon in [&mbp, &vm] {
        within(30, "both to see the task ran on both", || {
            let listed = daemon.kanna(&["task", "list"]).ok();
            listed.lines().any(|l| l.starts_with(&task[..9]) && l.contains("ran twice: ") && l.contains("mbp") && l.contains("vm"))
        });
    }
    assert!(holds(&mbp, &task) && holds(&vm, &task), "each keeps its copy until the user ends one");
}

fn phone(daemon: &Daemon, request: &str, mut args: Value) -> Value {
    args["request"] = json!(request);
    args["stream"] = json!(2);
    ask(daemon, "phone", args)
}

fn older_phone(daemon: &Daemon, request: &str, mut args: Value) -> Value {
    args["request"] = json!(request);
    ask(daemon, "phone", args)
}

fn on_the_desk(tasks: &Value) -> Vec<String> {
    tasks["tasks"].as_array().unwrap().iter().filter(|t| t["desk"] == true).map(|t| t["id"].as_str().unwrap().to_string()).collect()
}

fn listed(tasks: &Value, id: &str) -> Value {
    tasks["tasks"].as_array().unwrap().iter().find(|t| t["id"] == id).cloned().unwrap_or(Value::Null)
}

#[test]
fn a_phone_reads_and_steers_tasks_on_other_machines_through_its_planner_machine() {
    let (studio, mut vm) = (quick("studio"), quick("vm"));
    pair(&studio, &vm);
    let (here, there) = (clone(&studio, 0), clone(&vm, 0));
    let (codex, far) = (agent(&studio), agent(&vm));
    ask(&studio, "projects", json!({ "action": "touch", "folder": here }));
    ask(&vm, "projects", json!({ "action": "touch", "folder": there }));
    let repo = phone(&studio, "hello", json!({}))["projects"][0]["repo"].as_str().unwrap().to_string();

    let tasks: Vec<String> = ["One", "Two", "Three"].iter().map(|name| new_task(&vm, &there, &[name, "the brief", "--agent", &far])).collect();
    let mine = new_task(&studio, &here, &["Mine", "mine", "--agent", &codex]);
    let spare = new_task(&vm, &there, &["Spare", "spare", "--agent", &far]);
    within(15, "studio to know vm's tasks", || record(&studio, &spare)["state"] == "waiting");

    let shelf = phone(&studio, "tasks.list", json!({ "repo": repo }));
    assert_eq!(listed(&shelf, &tasks[0])["machine"], "vm", "{shelf}");
    assert!(listed(&shelf, &tasks[0])["awaySince"].is_null(), "live from the machine that has it: {shelf}");
    assert_eq!(listed(&shelf, &tasks[0])["desk"], false, "{shelf}");
    assert_eq!(listed(&shelf, &tasks[0])["status"], "waiting");
    assert_eq!((&shelf["desks"], &shelf["machines"], &shelf["limit"]), (&Value::Null, &json!(2), &json!(3)), "one Desk: {shelf}");
    assert_eq!(phone(&studio, "task.read", json!({ "task": spare }))["task"]["message"], "spare");

    assert_eq!(phone(&studio, "task.send", json!({ "task": spare, "id": "n1", "text": "and this" }))["state"], "waiting");
    within(15, "the note to reach studio's replica", || record(&studio, &spare)["notes"][0]["text"] == "and this");
    assert_eq!(phone(&studio, "task.read", json!({ "task": spare }))["thread"][0]["text"], "and this");

    for task in &tasks {
        let picked = phone(&studio, "task.pick", json!({ "task": task }));
        assert_eq!(picked["ok"], true, "{picked}");
    }
    within(15, "vm to start them", || tasks.iter().all(|task| record(&studio, task)["state"] == "started"));
    let shelf = phone(&studio, "tasks.list", json!({ "repo": repo }));
    assert_eq!(on_the_desk(&shelf), tasks, "one Desk, oldest first: {shelf}");
    assert_eq!(listed(&shelf, &tasks[0])["machine"], "vm", "the machine that runs it");
    let older = older_phone(&studio, "tasks.list", json!({ "repo": repo }));
    assert_eq!(older["desks"], json!([{ "machine": "studio", "open": false }]), "a phone from before one Desk has one to pick for: {older}");
    assert_eq!((&listed(&older, &tasks[0])["desk"], &listed(&older, &mine)["desk"]), (&json!("studio"), &Value::Null), "{older}");
    assert_eq!(older_phone(&studio, "task.read", json!({ "task": tasks[0] }))["task"]["desk"], "studio");
    assert_eq!(phone(&studio, "task.read", json!({ "task": tasks[0] }))["task"]["desk"], true);

    let full = phone(&studio, "task.pick", json!({ "task": mine }));
    assert_eq!(full["error"]["code"], "task_limit", "three on another machine fill the Desk: {full}");
    let made_room = phone(&studio, "task.pick", json!({ "task": mine, "room": tasks[2] }));
    assert_eq!(made_room["ok"], true, "{made_room}");
    assert_eq!(record(&studio, &tasks[2])["desk"]["on"], false, "shelved in the same write");
    let shelf = phone(&studio, "tasks.list", json!({ "repo": repo }));
    assert_eq!(on_the_desk(&shelf), [tasks[0].clone(), tasks[1].clone(), mine.clone()], "tasks on two machines on one Desk: {shelf}");
    assert_eq!(listed(&shelf, &mine)["machine"], "studio", "{shelf}");

    let moved = spare.clone();
    set_runners(&there, 0);
    vm.stop();
    within(30, "studio to see vm away", || listed(&phone(&studio, "tasks.list", json!({ "repo": repo })), &moved)["awaySince"].is_number());
    let last = phone(&studio, "tasks.list", json!({ "repo": repo }));
    assert_eq!(listed(&older_phone(&studio, "tasks.list", json!({ "repo": repo })), &moved)["unreachable"], true);
    assert_eq!(listed(&last, &moved)["name"], "Spare");
    assert_eq!(phone(&studio, "task.read", json!({ "task": moved }))["task"]["message"], "spare", "the record, with vm away");

    set_runners(&here, 1);
    within(60, "studio to take vm's task over and run it", || started(&studio).contains(&moved));
    let pane = ask(&studio, "tasks", json!({ "action": "list" }))["shelf"].as_array().unwrap().iter().find(|t| t["id"] == moved).and_then(|t| t["held"].as_str().map(String::from)).unwrap();
    within(15, "a note granted away to go with the first message", || studio.kanna(&["read", &pane]).ok().replace(['\n', '\r'], "").contains("[message from phone] and this"));
}

#[test]
fn a_phone_shows_an_away_machine_s_tasks_as_last_known_and_a_pick_of_one_waits_for_it() {
    let (studio, mut vm) = (machine("studio"), machine("vm"));
    pair(&studio, &vm);
    let (here, there) = (clone(&studio, 0), clone(&vm, 0));
    let far = agent(&vm);
    ask(&studio, "projects", json!({ "action": "touch", "folder": here }));
    ask(&vm, "projects", json!({ "action": "touch", "folder": there }));
    let repo = phone(&studio, "hello", json!({}))["projects"][0]["repo"].as_str().unwrap().to_string();
    let busy = new_task(&vm, &there, &["Busy", "work 600", "--agent", &far]);
    let later = new_task(&vm, &there, &["Later", "work 600", "--agent", &far]);
    within(15, "studio to know vm's tasks", || record(&studio, &later)["state"] == "waiting");
    let seen = |task: &str| listed(&phone(&studio, "tasks.list", json!({ "repo": repo })), task);
    assert_eq!(phone(&studio, "task.pick", json!({ "task": busy }))["ok"], true);
    within(60, "it to work on vm", || seen(&busy)["status"] == "working");
    let state = |task: &str| ask(&studio, "tasks", json!({ "action": "list" }))["projects"].as_array().unwrap().iter().flat_map(|p| p["desk"].as_array().unwrap().clone()).find(|t| t["id"] == task).map(|t| t["state"].clone());
    within(30, "studio to keep that state", || state(&busy) == Some(json!("working")));

    vm.stop();
    within(30, "studio to see vm away", || seen(&busy)["awaySince"].is_number());
    let last = seen(&busy);
    assert_eq!((&last["status"], &last["desk"], &last["machine"], &last["starts"]), (&json!("working"), &json!(true), &json!("vm"), &json!(false)), "its row stays, as last known: {last}");
    assert!(last["branch"].is_string() && last["agent"].is_string(), "{last}");

    let picked = phone(&studio, "task.pick", json!({ "task": later }));
    assert_eq!((&picked["ok"], &picked["starts"], &picked["away"]), (&json!(true), &json!(true), &json!(true)), "{picked}");
    let waits = seen(&later);
    assert_eq!((&waits["status"], &waits["desk"], &waits["starts"]), (&json!("waiting"), &json!(true), &json!(true)), "on the Desk at once: {waits}");
    let read = phone(&studio, "task.read", json!({ "task": later }));
    assert_eq!((&read["task"]["desk"], &read["task"]["starts"], &read["task"]["message"]), (&json!(true), &json!(true), &json!("work 600")), "{read}");
}

#[test]
fn a_phone_hears_which_machine_has_tasks_working_in_each_project() {
    let (studio, vm) = (quick("studio"), quick("vm"));
    pair(&studio, &vm);
    let (here, there) = (clone(&studio, 0), clone(&vm, 1));
    let far = agent(&vm);
    ask(&studio, "projects", json!({ "action": "touch", "folder": here }));
    ask(&vm, "projects", json!({ "action": "touch", "folder": there }));
    let repo = phone(&studio, "hello", json!({}))["projects"][0]["repo"].as_str().unwrap().to_string();
    let rows = |busy: &Value| busy["projects"].as_array().unwrap().iter().filter(|p| p["repo"] == repo.as_str()).cloned().collect::<Vec<_>>();
    assert_eq!(rows(&phone(&studio, "projects.busy", json!({}))), Vec::<Value>::new(), "nothing busy, nothing listed");

    new_task(&vm, &there, &["Busy", "work 600", "--agent", &far]);
    within(60, "vm's task to work", || rows(&phone(&studio, "projects.busy", json!({}))) == vec![json!({ "repo": repo, "machine": "vm", "working": 1, "needs": 0 })]);
}
