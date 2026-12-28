mod support;

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use support::{cli, Daemon, Run};

const ORIGIN: &str = "https://example.com/team/notes.git";

fn pair(joiner: &Daemon, offerer: &Daemon) {
    let app = joiner.app();
    let mut waiting = cli(&offerer.dir).env("KANNA_SOCKET", offerer.socket()).args(["machine", "pair", "--json"]).stdout(Stdio::piped()).spawn().unwrap();
    let mut lines = BufReader::new(waiting.stdout.take().unwrap()).lines();
    let offer: Value = serde_json::from_str(&lines.next().unwrap().unwrap()).unwrap();
    let peer = format!("{}@127.0.0.1:{}", offer["key"].as_str().unwrap(), offer["port"]);
    joiner.kanna(&["machine", "pair", offer["code"].as_str().unwrap(), "--peer", &peer]).ok();
    assert!(waiting.wait().unwrap().success());
    app.quit();
}

fn machine(name: &str) -> Daemon {
    let daemon = Daemon::start();
    daemon.kanna(&["machine", "name", name]).ok();
    daemon
}

fn key(daemon: &Daemon) -> String {
    daemon.kanna(&["machine", "--json"]).json()["key"].as_str().unwrap().to_string()
}

fn ask(daemon: &Daemon, cmd: &str, args: Value) -> Value {
    let stream = UnixStream::connect(daemon.socket()).unwrap();
    writeln!(&stream, "{}", json!({ "id": 1, "cmd": cmd, "args": args })).unwrap();
    let mut line = String::new();
    BufReader::new(&stream).read_line(&mut line).unwrap();
    serde_json::from_str(&line).unwrap()
}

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

fn git(dir: &Path, args: &[&str]) {
    assert!(Command::new("git").args(["-c", "user.email=e@e", "-c", "user.name=e"]).args(args).current_dir(dir).stdout(Stdio::null()).stderr(Stdio::null()).status().unwrap().success(), "git {args:?}");
}

/// A clone of the team's notes repo where this machine's Kanna keeps its projects, and this machine's runners.
fn clone(daemon: &Daemon, runners: usize) -> PathBuf {
    let repo = daemon.dir.join("home/.kanna-v4/repos/team/notes");
    std::fs::create_dir_all(repo.join(".kanna")).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "first"]);
    git(&repo, &["remote", "add", "origin", ORIGIN]);
    let repo = repo.canonicalize().unwrap();
    set_runners(&repo, runners);
    repo
}

fn set_runners(repo: &Path, runners: usize) {
    let mine = repo.ancestors().nth(3).unwrap().join("config.json");
    std::fs::write(mine, json!({ "version": 1, "shelf": { "runners": runners } }).to_string()).unwrap();
}

fn agent(daemon: &Daemon) -> String {
    let dir = daemon.dir.join("agents");
    std::fs::create_dir_all(&dir).unwrap();
    let mock = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/mock-agent/mock-agent").canonicalize().unwrap();
    let _ = std::os::unix::fs::symlink(mock, dir.join("codex"));
    dir.join("codex").to_string_lossy().into_owned()
}

fn new_task(daemon: &Daemon, repo: &Path, args: &[&str]) -> String {
    let mut all = vec!["task", "new"];
    all.extend(args);
    all.push("--json");
    let output = cli(&daemon.dir).current_dir(repo).env("KANNA_SOCKET", daemon.socket()).args(&all).output().unwrap();
    let made: Value = serde_json::from_str(&Run::from(&all, output).ok()).unwrap();
    made["task"]["id"].as_str().unwrap().to_string()
}

fn within(seconds: u64, what: &str, mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(seconds);
    while !ready() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// The tasks a machine has started, from its own Shelf.
fn started(daemon: &Daemon) -> Vec<String> {
    let listed = ask(daemon, "tasks", json!({ "action": "list" }));
    listed["shelf"].as_array().unwrap().iter().filter(|t| t["folder"].is_string()).map(|t| t["id"].as_str().unwrap().to_string()).collect()
}

fn holds(daemon: &Daemon, task: &str) -> bool {
    ask(daemon, "tasks", json!({ "action": "list" }))["shelf"].as_array().unwrap().iter().any(|t| t["id"] == task)
}

fn record(daemon: &Daemon, task: &str) -> Value {
    ask(daemon, "replica", json!({ "action": "list" }))["records"].as_array().unwrap().iter().find(|r| r["task"] == task).cloned().unwrap_or(Value::Null)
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
    assert!(listed.lines().any(|l| l.starts_with(&task[..9]) && l.contains("on mbp") && l.contains("waiting")), "{listed}");

    mbp.restart();
    within(60, "vm to get the task once mbp is back", || started(&vm).contains(&task));
    assert!(!holds(&mbp, &task));
    assert_eq!(worktrees(&here), Vec::<String>::new());
}

fn quick(name: &str) -> Daemon {
    let daemon = Daemon::start_with(&[("KANNA_TAKEOVER_AFTER", "5")]);
    daemon.kanna(&["machine", "name", name]).ok();
    daemon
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
    let listed = mbp.kanna(&["task", "list"]).ok();
    assert!(listed.lines().any(|l| l.starts_with(&task[..9]) && l.contains("on vm") && l.contains("started")), "{listed}");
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
    ask(daemon, "phone", args)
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
    assert!(listed(&shelf, &tasks[0])["unreachable"].is_null(), "live from the machine that has it: {shelf}");
    assert_eq!(listed(&shelf, &tasks[0])["status"], "waiting");
    let desks: Vec<&str> = shelf["desks"].as_array().unwrap().iter().filter_map(|d| d["machine"].as_str()).collect();
    assert_eq!(desks, ["studio", "vm"], "both are Macs, neither open: {shelf}");
    assert_eq!(phone(&studio, "task.read", json!({ "task": spare }))["task"]["message"], "spare");

    assert_eq!(phone(&studio, "task.send", json!({ "task": spare, "id": "n1", "text": "and this" }))["state"], "waiting");
    within(15, "the note to reach studio's replica", || record(&studio, &spare)["notes"][0]["text"] == "and this");
    assert_eq!(phone(&studio, "task.read", json!({ "task": spare }))["thread"][0]["text"], "and this");

    for task in &tasks {
        let picked = phone(&studio, "task.pick", json!({ "task": task, "desk": "studio" }));
        assert_eq!(picked["ok"], true, "{picked}");
    }
    within(15, "the claims to reach studio", || tasks.iter().all(|task| record(&studio, task)["claim"] == "studio"));
    assert_eq!(listed(&phone(&studio, "tasks.list", json!({ "repo": repo })), &tasks[0])["desk"], "studio");

    let full = phone(&studio, "task.pick", json!({ "task": mine, "desk": "studio" }));
    assert_eq!(full["error"]["code"], "task_limit", "three on other machines fill a Desk here: {full}");
    let made_room = phone(&studio, "task.pick", json!({ "task": mine, "desk": "studio", "room": tasks[2] }));
    assert_eq!(made_room["ok"], true, "{made_room}");
    within(15, "the shelve to reach studio", || record(&studio, &tasks[2])["claim"].is_null());

    let moved = spare.clone();
    set_runners(&there, 0);
    vm.stop();
    let last = phone(&studio, "tasks.list", json!({ "repo": repo }));
    assert_eq!(listed(&last, &moved)["unreachable"], true, "as last known: {last}");
    assert_eq!(listed(&last, &moved)["name"], "Spare");
    assert_eq!(phone(&studio, "task.read", json!({ "task": moved }))["task"]["message"], "spare", "the record, with vm away");

    set_runners(&here, 1);
    within(60, "studio to take vm's task over and run it", || started(&studio).contains(&moved));
    let pane = ask(&studio, "tasks", json!({ "action": "list" }))["shelf"].as_array().unwrap().iter().find(|t| t["id"] == moved).and_then(|t| t["held"].as_str().map(String::from)).unwrap();
    within(15, "a note granted away to go with the first message", || studio.kanna(&["read", &pane]).ok().replace(['\n', '\r'], "").contains("[message from phone] and this"));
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

fn list_in(daemon: &Daemon, repo: &Path, args: &[&str]) -> String {
    let mut all = vec!["task", "list"];
    all.extend(args);
    let output = cli(&daemon.dir).current_dir(repo).env("KANNA_SOCKET", daemon.socket()).args(&all).output().unwrap();
    Run::from(&all, output).ok()
}

#[test]
fn a_task_on_this_app_s_desk_lists_under_its_desk_wherever_it_runs_and_the_machine_running_it_says_whose_desk() {
    let (mbp, studio) = (machine("mbp"), machine("studio"));
    pair(&mbp, &studio);
    let (here, there) = (clone(&mbp, 0), clone(&studio, 0));
    let codex = agent(&studio);
    let task = new_task(&studio, &there, &["Studio work", "work 1", "--agent", &codex]);
    let picked = ask(&studio, "tasks", json!({ "action": "pick", "task": task, "desk": "mbp" }));
    assert_eq!(picked["ok"], true, "{picked}");
    within(15, "mbp to see the Studio started the task for mbp's Desk", || record(&mbp, &task)["claim"] == "mbp" && record(&mbp, &task)["state"] == "started");

    let listed = list_in(&mbp, &here, &[]);
    let desk = listed.split("\n\n").next().unwrap();
    assert!(desk.starts_with("Desk\n") && desk.lines().any(|l| l.starts_with(&task[..9]) && l.contains("Studio work") && l.ends_with("on studio")), "mbp's Desk has the task the Studio runs: {listed}");
    assert!(!listed.contains("Other machines"), "and not under Other machines too: {listed}");
    let json: Value = serde_json::from_str(&list_in(&mbp, &here, &["--json"])).unwrap();
    let on_desk = json["tasks"].as_array().unwrap().iter().find(|t| t["task"] == task.as_str()).cloned().unwrap_or(Value::Null);
    assert_eq!(on_desk["machine"], "studio", "{json}");
    assert!(json["elsewhere"].as_array().unwrap().iter().all(|t| t["id"] != task.as_str()), "{json}");

    let resting = || ask(&studio, "tasks", json!({ "action": "list" }))["desk"].as_array().unwrap().iter().find(|t| t["id"] == task.as_str()).map_or(Value::Null, |t| t["idleSince"].clone());
    within(30, "the Studio's agent to end its turn", || resting().is_f64());
    let listed = list_in(&mbp, &here, &[]);
    assert!(listed.lines().any(|l| l.contains("Studio work  idle") && l.ends_with("  idle <1m  on studio")), "mbp asks the Studio how long its agent has been idle: {listed}");
    let json: Value = serde_json::from_str(&list_in(&mbp, &here, &["--json"])).unwrap();
    assert_eq!(json["tasks"][0]["idleSince"], resting(), "the time is the Studio's own, not when mbp heard: {json}");

    let there_listed = list_in(&studio, &there, &[]);
    assert!(there_listed.starts_with("Desk\n(empty)\n"), "the Studio's own Desk doesn't have mbp's task: {there_listed}");
    assert!(there_listed.contains("\n\nOther Desks\n") && there_listed.lines().any(|l| l.starts_with(&task[..9]) && l.ends_with("on mbp's Desk")), "it says whose Desk: {there_listed}");
    let json: Value = serde_json::from_str(&list_in(&studio, &there, &["--json"])).unwrap();
    assert!(json["tasks"].as_array().unwrap().is_empty(), "{json}");
    assert_eq!(json["otherDesks"][0]["task"], task.as_str(), "{json}");
    assert_eq!(json["otherDesks"][0]["desk"], "mbp", "{json}");
}
