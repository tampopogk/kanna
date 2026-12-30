mod support;

use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use support::machines::{ask, clone, git, new_task, pair, record, within, ORIGIN};
use support::{cli, Daemon, Run};

const CAT: &str = "/bin/cat";

struct Mac {
    daemon: Daemon,
    agents: PathBuf,
    repo: PathBuf,
    planner: String,
}

impl Drop for Mac {
    fn drop(&mut self) {
        if let Some(kept) = std::env::var_os("KANNA_TEST_LOGS") {
            let _ = std::fs::copy(self.daemon.dir.join("daemon.log"), Path::new(&kept).join(self.agents.file_name().unwrap()));
        }
        let _ = std::fs::remove_dir_all(&self.agents);
    }
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

fn machine(name: &str) -> Mac {
    let agents = std::env::temp_dir().join(format!("knews{}-{name}-{:?}", std::process::id(), std::thread::current().id()).replace(['(', ')'], ""));
    let _ = std::fs::remove_dir_all(&agents);
    std::fs::create_dir_all(&agents).unwrap();
    std::os::unix::fs::symlink(root().join("tools/mock-agent/mock-agent"), agents.join("claude")).unwrap();
    let (claude, script) = (agents.join("claude").to_string_lossy().into_owned(), root().join("apps/kanna/Resources/planner.sh").to_string_lossy().into_owned());
    let daemon = Daemon::start_with(&[("KANNA_PLANNING_AGENTS", claude.as_str()), ("KANNA_PLANNER_SCRIPT", script.as_str())]);
    daemon.kanna(&["machine", "name", name]).ok();
    let repo = clone(&daemon, 0);
    std::fs::write(daemon.dir.join("home/.kanna-v4/config.json"), json!({ "version": 1, "planning": { "agent": "claude" }, "agents": { "prompts": "ask" }, "shelf": { "runners": 0 } }).to_string()).unwrap();
    Mac { daemon, agents, repo, planner: String::new() }
}

fn plan(mac: &mut Mac) {
    let opened = ask(&mac.daemon, "tasks", json!({ "action": "plan", "app": "daemon", "folder": mac.repo, "script": root().join("apps/kanna/Resources/planner.sh") }));
    assert_eq!(opened["ok"], true, "{opened}");
    mac.planner = opened["pane"].as_str().unwrap().to_string();
    within(30, "the planner to be at its prompt", || {
        let listed = ask(&mac.daemon, "list", json!({}));
        listed["panes"].as_array().unwrap().iter().any(|p| p["id"] == mac.planner.as_str() && p["status"] == "idle")
    });
}

fn as_planner(mac: &Mac, args: &[&str]) -> Run {
    let output = cli(&mac.daemon.dir).current_dir(&mac.repo).env("KANNA_SOCKET", mac.daemon.socket()).env("KANNA_TERMINAL", &mac.planner).args(args).output().unwrap();
    Run::from(args, output)
}

fn planning() -> (Mac, Mac) {
    let (mut mbp, mut vm) = (machine("mbp"), machine("vm"));
    pair(&mbp.daemon, &vm.daemon);
    let known = [&mbp, &vm].map(|mac| new_task(&mac.daemon, &mac.repo, &["Known", "go", "--agent", CAT]));
    within(30, "both machines to have met", || [&mbp, &vm].iter().all(|mac| known.iter().all(|task| record(&mac.daemon, task)["state"].is_string())));
    plan(&mut mbp);
    plan(&mut vm);
    (mbp, vm)
}

fn told(mac: &Mac) -> Vec<Vec<String>> {
    let listed = mac.daemon.kanna_in(&mac.repo, &["task", "messages", "--json"]).json();
    let news = |m: &&Value| m["from"] == "desk";
    let line = |line: &str| line.find('"').map_or_else(|| line.to_string(), |at| line[at..].to_string());
    listed["messages"].as_array().unwrap().iter().filter(news).map(|m| m["text"].as_str().unwrap().lines().map(line).collect()).collect()
}

fn hears(mac: &Mac, name: &str, before: usize, lines: &[&str]) {
    let news = || told(mac).into_iter().skip(before).flatten().collect::<Vec<_>>();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(40);
    while news().len() < lines.len() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    assert_eq!(news(), lines, "{name}'s planner\n{}", std::fs::read_to_string(mac.daemon.dir.join("daemon.log")).unwrap_or_default());
}

fn picked(mac: &Mac, task: &str) -> Value {
    record(&mac.daemon, task)["desk"]["on"].clone()
}

fn settle() {
    std::thread::sleep(std::time::Duration::from_secs(8));
}

#[test]
fn a_change_on_either_machine_reaches_both_planners_once_and_never_the_one_that_made_it() {
    let (mbp, vm) = planning();
    let docs = new_task(&vm.daemon, &vm.repo, &["Docs pass", "go", "--agent", CAT]);
    hears(&mbp, "mbp", 0, &["\"Docs pass\" (on vm) was made on the Shelf by you"]);
    hears(&vm, "vm", 0, &["\"Docs pass\" was made on the Shelf by you"]);

    as_planner(&mbp, &["task", "pick", &docs]).ok();
    hears(&vm, "vm", 1, &["\"Docs pass\" moved to the Desk"]);
    within(20, "vm to start it", || record(&vm.daemon, &docs)["state"] == "started");
    as_planner(&vm, &["task", "shelve", &docs]).ok();
    hears(&mbp, "mbp", 1, &["\"Docs pass\" (on vm) moved to the Shelf"]);
    settle();
    assert_eq!((told(&mbp).len(), told(&vm).len()), (2, 2), "neither planner hears its own change");

    mbp.daemon.kanna_in(&mbp.repo, &["task", "pick", &docs]).ok();
    hears(&mbp, "mbp", 2, &["\"Docs pass\" (on vm) moved to the Desk"]);
    hears(&vm, "vm", 2, &["\"Docs pass\" moved to the Desk"]);
    let ours = new_task(&mbp.daemon, &mbp.repo, &["Ours", "go", "--agent", CAT]);
    hears(&mbp, "mbp", 3, &["\"Ours\" was made on the Shelf by you"]);
    hears(&vm, "vm", 3, &["\"Ours\" (on mbp) was made on the Shelf by you"]);
    let made = as_planner(&vm, &["task", "new", "Planned", "go", "--agent", CAT, "--after", &ours, "--json"]).json()["task"]["id"].as_str().unwrap().to_string();
    let after = told_line(&mbp, 4);
    assert!(after.starts_with("\"Planned\" (on vm) was made on the Shelf by the planner of notes on vm, waiting for task-") && after.ends_with("\"Ours\""), "{after}");

    as_planner(&mbp, &["task", "done", &docs]).ok();
    hears(&vm, "vm", 4, &["\"Docs pass\" ended and left the Desk, not merged into main"]);
    vm.daemon.kanna_in(&vm.repo, &["task", "done", &made]).ok();
    hears(&mbp, "mbp", 5, &["\"Planned\" (on vm) was taken off the Shelf"]);
    settle();
    assert_eq!((told(&mbp).len(), told(&vm).len()), (6, 6), "mbp's planner ended one from its own machine, and isn't told");
}

fn told_line(mac: &Mac, before: usize) -> String {
    within(40, "one more message", || told(mac).len() > before);
    told(mac)[before].join("\n")
}

#[test]
fn after_time_apart_the_outcome_comes_in_one_message_and_a_restart_neither_repeats_nor_loses_it() {
    let (mut mbp, mut vm) = planning();
    let tasks: Vec<String> = ["One", "Two", "Three"].iter().map(|name| new_task(&vm.daemon, &vm.repo, &[name, "go", "--agent", CAT])).collect();
    for mac in [&mbp, &vm] {
        within(40, "both planners to know the tasks", || told(mac).iter().flatten().count() == 3);
    }
    let (first, second) = (told(&mbp).len(), told(&vm).len());

    vm.daemon.stop();
    for (task, verb) in [(&tasks[0], "pick"), (&tasks[1], "pick"), (&tasks[1], "shelve")] {
        mbp.daemon.kanna_in(&mbp.repo, &["task", verb, task]).ok();
    }
    hears(&mbp, "mbp", first, &["\"One\" (on vm) moved to the Desk"]);
    mbp.daemon.kanna_in(&mbp.repo, &["task", "pick", &tasks[2]]).ok();
    mbp.daemon.restart();
    hears(&mbp, "mbp", first + 1, &["\"Three\" (on vm) moved to the Desk"]);
    vm.daemon.restart();
    hears(&vm, "vm", second, &["\"One\" moved to the Desk", "\"Three\" moved to the Desk"]);
    assert_eq!(told(&vm).len(), second + 1, "in one message: {:?}", told(&vm));
    assert_eq!(picked(&vm, &tasks[1]), false);

    mbp.daemon.restart();
    vm.daemon.restart();
    settle();
    assert_eq!((told(&mbp).len(), told(&vm).len()), (first + 2, second + 1), "nothing is told again");
}

#[test]
fn a_machine_paired_later_brings_no_old_news() {
    let (mut mbp, vm) = (machine("mbp"), machine("vm"));
    let old = new_task(&vm.daemon, &vm.repo, &["Old", "go", "--agent", CAT]);
    plan(&mut mbp);
    pair(&mbp.daemon, &vm.daemon);
    within(30, "mbp to know vm's task", || record(&mbp.daemon, &old)["state"].is_string());
    settle();
    assert!(told(&mbp).is_empty(), "{:?}", told(&mbp));
    vm.daemon.kanna_in(&vm.repo, &["task", "pick", &old]).ok();
    hears(&mbp, "mbp", 0, &["\"Old\" (on vm) moved to the Desk"]);
}

#[test]
fn a_merge_reaches_the_other_machines_planner_as_queued_then_landed() {
    let mbp_and_vm = planning();
    let (mbp, vm) = (&mbp_and_vm.0, &mbp_and_vm.1);
    std::fs::write(vm.repo.join(".kanna/config.json"), json!({ "version": 1, "merge": { "test": "sleep 4" } }).to_string()).unwrap();
    git(&vm.repo, &["add", "-A"]);
    git(&vm.repo, &["commit", "-q", "-m", "tests"]);
    let origin = vm.daemon.dir.join("origin.git").to_string_lossy().into_owned();
    git(&vm.repo, &["clone", "-q", "--bare", ".", &origin]);
    git(&vm.repo, &["config", &format!("url.{origin}.insteadOf"), ORIGIN]);
    git(&vm.repo, &["fetch", "-q", "origin"]);
    let task = new_task(&vm.daemon, &vm.repo, &["Fix", "go", "--agent", CAT]);
    as_planner(vm, &["task", "pick", &task]).ok();
    hears(mbp, "mbp", 0, &["\"Fix\" (on vm) was made on the Shelf by you", "\"Fix\" (on vm) moved to the Desk"]);
    let folder = vm.repo.join(".kanna-worktrees").join(&task);
    std::fs::write(folder.join("fix.txt"), "fixed\n").unwrap();
    git(&folder, &["add", "-A"]);
    git(&folder, &["commit", "-q", "-m", "fix"]);
    let before = told(mbp).len();
    vm.daemon.kanna_in(&vm.repo, &["task", "merge", &task, "-m", "a fix"]).ok();
    hears(mbp, "mbp", before, &["\"Fix\" (on vm) went into the merge queue"]);
    let landed = told_line(mbp, before + 1);
    assert_eq!(landed, "\"Fix\" (on vm) merged into main and left the merge queue");
}

#[test]
fn a_planner_that_moves_takes_what_it_was_told_along_and_hears_the_rest_where_it_is() {
    let (mut mbp, vm) = (machine("mbp"), machine("vm"));
    pair(&mbp.daemon, &vm.daemon);
    let tasks = ["One", "Two"].map(|name| new_task(&mbp.daemon, &mbp.repo, &[name, "go", "--agent", CAT]));
    within(30, "vm to know the tasks", || tasks.iter().all(|task| record(&vm.daemon, task)["state"].is_string()));
    plan(&mut mbp);
    let screen = ask(&mbp.daemon, "read", json!({ "pane": mbp.planner }))["text"].as_str().unwrap().to_string();
    let session = screen.lines().find_map(|l| l.trim().strip_prefix("session ")).unwrap().to_string();
    let slug: String = mbp.repo.to_string_lossy().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let transcripts = mbp.daemon.dir.join("home/.claude/projects").join(slug);
    std::fs::create_dir_all(&transcripts).unwrap();
    std::fs::write(transcripts.join(format!("{session}.jsonl")), "{\"type\":\"user\",\"text\":\"what we decided\"}\n").unwrap();
    as_planner(&mbp, &["task", "pick", &tasks[0]]).ok();

    as_planner(&mbp, &["planner", "move", "vm"]).ok();
    within(60, "the planner to be gone from mbp", || mbp.daemon.kanna_in(&mbp.repo, &["planner", "list", "--json"]).json()["gone"].is_object());
    settle();
    assert_eq!((told(&mbp).len(), told(&vm).len()), (0, 0), "it isn't told what it did before it moved: {:?}", told(&vm));
    mbp.daemon.kanna_in(&mbp.repo, &["task", "shelve", &tasks[0]]).ok();
    hears(&vm, "vm", 0, &["\"One\" (on mbp) moved to the Shelf"]);
    settle();
    assert_eq!((told(&mbp).len(), told(&vm).len()), (0, 1), "mbp's daemon tells it nothing more");
}
