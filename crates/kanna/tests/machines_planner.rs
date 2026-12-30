mod support;

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use support::{cli, Daemon};

const ORIGIN: &str = "https://example.com/team/notes.git";

struct Mac {
    daemon: Daemon,
    agents: PathBuf,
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

fn machine(name: &str, extra: &[(&str, &str)]) -> Mac {
    let agents = std::env::temp_dir().join(format!("kplan{}-{name}-{:?}", std::process::id(), std::thread::current().id()).replace(['(', ')'], ""));
    let _ = std::fs::remove_dir_all(&agents);
    std::fs::create_dir_all(&agents).unwrap();
    std::os::unix::fs::symlink(root().join("tools/mock-agent/mock-agent"), agents.join("claude")).unwrap();
    let (claude, script) = (agents.join("claude").to_string_lossy().into_owned(), root().join("apps/kanna/Resources/planner.sh").to_string_lossy().into_owned());
    let mut env = vec![("KANNA_PLANNING_AGENTS", claude.as_str()), ("KANNA_PLANNER_SCRIPT", script.as_str())];
    env.extend(extra);
    let daemon = Daemon::start_with(&env);
    daemon.kanna(&["machine", "name", name]).ok();
    std::fs::create_dir_all(daemon.dir.join("home/.kanna-v4")).unwrap();
    std::fs::write(daemon.dir.join("home/.kanna-v4/config.json"), json!({ "version": 1, "planning": { "agent": "claude" }, "agents": { "prompts": "ask" }, "shelf": { "runners": 0 } }).to_string()).unwrap();
    Mac { daemon, agents }
}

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

fn ask(daemon: &Daemon, cmd: &str, args: Value) -> Value {
    let stream = UnixStream::connect(daemon.socket()).unwrap();
    writeln!(&stream, "{}", json!({ "id": 1, "cmd": cmd, "args": args })).unwrap();
    let mut line = String::new();
    BufReader::new(&stream).read_line(&mut line).unwrap();
    serde_json::from_str(&line).unwrap()
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git").args(["-c", "user.email=e@e", "-c", "user.name=e"]).args(args).current_dir(dir).output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn place(mac: &Mac) -> PathBuf {
    mac.daemon.dir.join("home/.kanna-v4/repos/team/notes")
}

fn clone(mac: &Mac) -> PathBuf {
    let repo = place(mac);
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("README.md"), "# Notes\n").unwrap();
    git(&repo, &["add", "-A"]);
    Command::new("git").args(["-c", "user.email=e@e", "-c", "user.name=e", "commit", "-q", "-m", "first"]).env("GIT_AUTHOR_DATE", "2026-01-01T00:00:00Z").env("GIT_COMMITTER_DATE", "2026-01-01T00:00:00Z").current_dir(&repo).status().unwrap();
    git(&repo, &["remote", "add", "origin", ORIGIN]);
    repo.canonicalize().unwrap()
}

fn within(seconds: u64, what: &str, mac: &[&Mac], mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(seconds);
    while !ready() {
        if Instant::now() > deadline {
            let logs: Vec<String> = mac.iter().map(|m| format!("{}\n{}", std::fs::read_to_string(m.daemon.dir.join("daemon.log")).unwrap_or_default(), planner(m).map_or_else(|| "no planner".into(), |p| screen(m, &p)))).collect();
            panic!("timed out waiting for {what}\n{}", logs.join("\n=====\n"));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn planner(mac: &Mac) -> Option<String> {
    let listed = ask(&mac.daemon, "list", json!({}));
    listed["workspaces"].as_array()?.iter().find(|w| w["where"].get("planner").is_some()).and_then(|w| w["dock"]["pane"].as_str().map(String::from))
}

fn screen(mac: &Mac, pane: &str) -> String {
    ask(&mac.daemon, "read", json!({ "pane": pane }))["text"].as_str().unwrap_or_default().to_string()
}

fn status(mac: &Mac) -> String {
    let Some(pane) = planner(mac) else { return String::new() };
    ask(&mac.daemon, "list", json!({}))["panes"].as_array().unwrap().iter().find(|p| p["id"] == pane.as_str()).and_then(|p| p["status"].as_str().map(String::from)).unwrap_or_default()
}

fn transcript(mac: &Mac, repo: &Path, session: &str) -> PathBuf {
    let slug: String = repo.to_string_lossy().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    mac.daemon.dir.join("home/.claude/projects").join(slug).join(format!("{session}.jsonl"))
}

fn started(mac: &Mac, repo: &Path) -> (String, String) {
    started_for(mac, repo, "daemon")
}

fn started_for(mac: &Mac, repo: &Path, app: &str) -> (String, String) {
    let opened = ask(&mac.daemon, "tasks", json!({ "action": "plan", "app": app, "folder": repo, "script": root().join("apps/kanna/Resources/planner.sh") }));
    assert_eq!(opened["ok"], true, "{opened}");
    let pane = opened["pane"].as_str().unwrap().to_string();
    let mut session = String::new();
    within(30, "the planner to say its session", &[mac], || {
        session = screen(mac, &pane).lines().find_map(|l| l.trim().strip_prefix("session ").map(String::from)).unwrap_or_default();
        !session.is_empty() && status(mac) == "idle"
    });
    let file = transcript(mac, repo, &session);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "{\"type\":\"user\",\"text\":\"what we decided\"}\n").unwrap();
    (pane, session)
}

fn runs(mac: &Mac, session: &str) -> bool {
    planner(mac).is_some_and(|pane| screen(mac, &pane).contains(&format!("resumed {session}"))) && status(mac) == "idle"
}

fn listed(mac: &Mac, repo: &Path) -> Value {
    mac.daemon.kanna_in(repo, &["planner", "list", "--json"]).json()
}

fn gone(mac: &Mac, repo: &Path) -> bool {
    listed(mac, repo)["gone"].is_object()
}

fn told(mac: &Mac, repo: &Path, text: &str) -> usize {
    let messages = mac.daemon.kanna_in(repo, &["task", "messages", "--json"]).json();
    messages["messages"].as_array().unwrap().iter().filter(|m| m["text"].as_str().unwrap().contains(text) && m["remote"].is_null()).count()
}

fn schedules(mac: &Mac, repo: &Path) -> Vec<String> {
    let mut names: Vec<String> = ask(&mac.daemon, "schedule", json!({ "action": "list", "repo": repo }))["schedules"].as_array().unwrap().iter().filter_map(|s| s["name"].as_str().map(String::from)).collect();
    names.sort();
    names
}

#[test]
fn a_planner_moves_to_a_machine_without_the_project_and_back_as_the_same_conversation() {
    let (mbp, vm) = (machine("mbp", &[]), machine("vm", &[]));
    pair(&mbp.daemon, &vm.daemon);
    let here = clone(&mbp);
    let (pane, session) = started(&mbp, &here);
    std::fs::write(here.join("draft.md"), "not committed\n").unwrap();
    mbp.daemon.kanna_in(&here, &["schedule", "add", "daily 18:00", "planner", "Summarise.", "--name", "evening"]).ok();
    let before = std::fs::read(transcript(&mbp, &here, &session)).unwrap();

    let out = mbp.daemon.kanna_as(&pane, &["planner", "move", "vm"]).ok();
    for part in ["Moving to vm when this turn ends", "clones it", "draft.md"] {
        assert!(out.contains(part), "{part}: {out}");
    }
    let there = place(&vm);
    within(60, "the planner to run on vm", &[&mbp, &vm], || there.is_dir() && runs(&vm, &session));
    let there = there.canonicalize().unwrap();
    within(20, "mbp to know it's gone", &[&mbp, &vm], || gone(&mbp, &here));
    assert_eq!(std::fs::read(transcript(&vm, &there, &session)).unwrap(), before, "the conversation came whole");
    within(10, "mbp's copy to be put aside", &[&mbp], || !transcript(&mbp, &here, &session).exists());
    assert_eq!(git(&there, &["rev-parse", "main"]), git(&here, &["rev-parse", "main"]));
    assert_eq!(git(&there, &["remote", "get-url", "origin"]), ORIGIN);
    assert_eq!(told(&vm, &there, "You're on vm now, moved from mbp"), 1);
    assert_eq!(told(&vm, &there, "uncommitted changes in draft.md"), 1);
    assert_eq!((schedules(&mbp, &here), schedules(&vm, &there)), (vec![], vec!["evening".to_string(), "quiz".to_string()]), "its schedules went with it, with one quiz");

    mbp.daemon.kanna_in(&here, &["task", "send", "planner", "sent after it left"]).ok();
    within(20, "a message left on mbp to reach vm", &[&mbp, &vm], || told(&vm, &there, "sent after it left") == 1);
    std::thread::sleep(Duration::from_secs(4));
    assert_eq!(told(&vm, &there, "sent after it left"), 1, "read once");

    let mut longer = before.clone();
    longer.extend(b"{\"type\":\"user\",\"text\":\"said on vm\"}\n");
    std::fs::write(transcript(&vm, &there, &session), &longer).unwrap();
    git(&there, &["commit", "-q", "--allow-empty", "-m", "made on vm"]);
    std::fs::remove_file(here.join("draft.md")).unwrap();
    within(20, "vm's planner to be idle", &[&vm], || status(&vm) == "idle");
    mbp.daemon.kanna_in(&here, &["planner", "move", "--back"]).ok();
    within(60, "the planner to run on mbp again", &[&mbp, &vm], || runs(&mbp, &session) && !gone(&mbp, &here));
    within(20, "vm to know it's gone", &[&mbp, &vm], || gone(&vm, &there));
    assert_eq!(std::fs::read(transcript(&mbp, &here, &session)).unwrap(), longer, "with what was said on vm");
    assert_eq!(git(&here, &["log", "-1", "--format=%s"]), "made on vm", "main was fast-forwarded");
    assert_eq!(schedules(&mbp, &here), ["evening", "quiz"]);
}

#[test]
fn a_planner_already_there_is_kept_aside_and_can_be_resumed() {
    let (mbp, vm) = (machine("mbp", &[]), machine("vm", &[]));
    pair(&mbp.daemon, &vm.daemon);
    let (here, there) = (clone(&mbp), clone(&vm));
    let (pane, session) = started(&mbp, &here);
    let (_, theirs) = started(&vm, &there);
    mbp.daemon.kanna_as(&pane, &["planner", "move", "vm"]).ok();
    within(60, "the planner to run on vm", &[&mbp, &vm], || runs(&vm, &session));
    within(20, "mbp to know it's gone", &[&mbp, &vm], || gone(&mbp, &here));
    let aside = listed(&vm, &there);
    assert_eq!(aside["aside"].as_array().unwrap().len(), 1, "{aside}");
    within(20, "vm's planner to be idle", &[&vm], || status(&vm) == "idle");
    vm.daemon.kanna_in(&there, &["planner", "resume", "1"]).ok();
    within(30, "vm's own planner to be back", &[&vm], || runs(&vm, &theirs));
    assert_eq!(listed(&vm, &there)["aside"].as_array().unwrap().len(), 1, "the moved one is kept aside in its turn");
}

#[test]
fn the_terminal_a_planner_left_on_a_desk_says_where_it_went_and_brings_it_back() {
    let (mbp, vm) = (machine("mbp", &[]), machine("vm", &[]));
    pair(&mbp.daemon, &vm.daemon);
    let (here, there) = (clone(&mbp), clone(&vm));
    let (pane, session) = started_for(&mbp, &here, "a-desk");
    mbp.daemon.kanna_as(&pane, &["planner", "move", "vm"]).ok();
    within(60, "the planner to run on vm", &[&mbp, &vm], || runs(&vm, &session));
    let log = std::fs::read_to_string(mbp.daemon.dir.join("daemon.log")).unwrap();
    assert!(!log.contains(&format!("claude in {pane} didn't")), "the agent's quit is heard, not waited out: {log}");
    within(20, "mbp's terminal to say where it went", &[&mbp], || screen(&mbp, &pane).contains("planner moved to vm at"));
    let page = screen(&mbp, &pane);
    assert!(page.contains("1  Bring it back here") && page.contains("2  Start a new planner here"), "{page}");
    within(20, "vm's planner to be idle", &[&vm], || status(&vm) == "idle");
    ask(&mbp.daemon, "send", json!({ "pane": pane, "text": "1", "enter": true }));
    within(60, "the planner to come back into its terminal", &[&mbp, &vm], || runs(&mbp, &session));
    within(20, "vm to know it's gone", &[&mbp, &vm], || gone(&vm, &there));
}

#[test]
fn a_move_that_cant_be_made_is_refused_and_the_planner_stays() {
    let (mbp, vm) = (machine("mbp", &[]), machine("vm", &[("KANNA_PLANNER_MOVE_BUILD", "9.9.9 (other)")]));
    pair(&mbp.daemon, &vm.daemon);
    let here = clone(&mbp);
    let (pane, _) = started(&mbp, &here);
    mbp.daemon.kanna_as(&pane, &["planner", "move", "vm"]).fails(1, "9.9.9 (other)");
    mbp.daemon.kanna_as(&pane, &["planner", "move", "nowhere"]).fails(4, "no machine \"nowhere\"");
    mbp.daemon.kanna_in(&here, &["planner", "move", "vm"]).fails(1, "only a project's planner moves itself");
    mbp.daemon.kanna_in(&here, &["planner", "move", "--back"]).fails(1, "didn't move away");
    assert_eq!(status(&mbp), "idle");
    assert!(!place(&vm).exists());
}

fn machine_with_a_bare_path(zshrc: impl FnOnce(&Mac) -> String) -> Mac {
    let vm = machine("vm", &[("KANNA_PLANNING_AGENTS", "claude"), ("SHELL", "/bin/zsh"), ("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")]);
    std::fs::write(vm.daemon.dir.join("home/.zshrc"), zshrc(&vm)).unwrap();
    vm
}

#[test]
fn a_planner_moves_where_only_the_interactive_shells_setup_finds_its_agent() {
    let (mbp, vm) = (machine("mbp", &[]), machine_with_a_bare_path(|vm| format!("[[ -t 0 && -t 1 ]] && export PATH=\"{}:$PATH\"\n", vm.agents.display())));
    pair(&mbp.daemon, &vm.daemon);
    let here = clone(&mbp);
    let (pane, session) = started(&mbp, &here);
    mbp.daemon.kanna_as(&pane, &["planner", "move", "vm"]).ok();
    within(60, "the planner to run on vm", &[&mbp, &vm], || runs(&vm, &session));
    within(20, "mbp to know it's gone", &[&mbp, &vm], || gone(&mbp, &here));
}

#[test]
fn a_planner_whose_agent_a_terminal_there_doesnt_find_is_refused() {
    let (mbp, vm) = (machine("mbp", &[]), machine_with_a_bare_path(|vm| format!("alias claude={}/claude\n", vm.agents.display())));
    pair(&mbp.daemon, &vm.daemon);
    let here = clone(&mbp);
    let (pane, _) = started(&mbp, &here);
    mbp.daemon.kanna_as(&pane, &["planner", "move", "vm"]).fails(1, "claude isn't installed on vm");
    assert_eq!(status(&mbp), "idle");
    assert!(!place(&vm).exists());
}

fn stays(extra: &[(&str, &str)], why: &str) {
    let (mbp, vm) = (machine("mbp", &[]), machine("vm", extra));
    pair(&mbp.daemon, &vm.daemon);
    let here = clone(&mbp);
    let (pane, session) = started(&mbp, &here);
    mbp.daemon.kanna_as(&pane, &["planner", "move", "vm"]).ok();
    within(60, "the planner to be told it stays", &[&mbp, &vm], || told(&mbp, &here, why) == 1);
    within(30, "the planner to carry on on mbp", &[&mbp, &vm], || runs(&mbp, &session));
    assert!(planner(&vm).is_none(), "nothing runs on vm");
    assert!(!place(&vm).exists(), "the clone made for it is gone");
    assert!(!transcript(&vm, &place(&vm), &session).exists());
}

#[test]
fn a_planner_whose_agent_doesnt_start_there_stays_here() {
    let broken = std::env::temp_dir().join(format!("kplan-broken-{}", std::process::id()));
    std::fs::create_dir_all(&broken).unwrap();
    std::fs::write(broken.join("claude"), "#!/bin/sh\nexit 3\n").unwrap();
    std::os::unix::fs::PermissionsExt::set_mode(&mut std::fs::metadata(broken.join("claude")).unwrap().permissions(), 0o755);
    Command::new("chmod").arg("755").arg(broken.join("claude")).status().unwrap();
    stays(&[("KANNA_PLANNING_AGENTS", &broken.join("claude").to_string_lossy())], "quit there as it started");
    let _ = std::fs::remove_dir_all(&broken);
}

fn exited(mac: &mut Mac) {
    let socket = mac.daemon.socket();
    within(40, "the daemon to stop where it's told", &[], || UnixStream::connect(&socket).is_err());
    mac.daemon.exited();
}

fn receiver_exits(step: &str) {
    let (mbp, mut vm) = (machine("mbp", &[("KANNA_PLANNER_MOVE_SEND", "60")]), machine("vm", &[("KANNA_PLANNER_MOVE_EXIT", step)]));
    pair(&mbp.daemon, &vm.daemon);
    let here = clone(&mbp);
    let (pane, session) = started(&mbp, &here);
    mbp.daemon.kanna_as(&pane, &["planner", "move", "vm"]).ok();
    exited(&mut vm);
    std::thread::sleep(Duration::from_secs(2));
    assert_ne!(status(&mbp), "idle", "it isn't resumed here while vm may have it");
    vm.daemon.unset("KANNA_PLANNER_MOVE_EXIT");
    vm.daemon.restart();
    within(60, "one planner to run once vm is back", &[&mbp, &vm], || runs(&vm, &session) != runs(&mbp, &session) && moved_or_stayed(&mbp, &here));
    std::thread::sleep(Duration::from_secs(4));
    assert!(runs(&vm, &session) != runs(&mbp, &session), "never two");
}

fn moved_or_stayed(mbp: &Mac, here: &Path) -> bool {
    listed(mbp, here)["moving"].is_null()
}

#[test]
fn a_receiver_that_stops_while_it_holds_the_planner_leaves_one_planner() {
    receiver_exits("held");
}

#[test]
fn a_receiver_that_stops_after_it_was_told_to_go_leaves_one_planner() {
    receiver_exits("installing");
}

#[test]
fn a_sender_that_stops_once_the_planner_is_given_hears_where_it_runs() {
    let (mut mbp, vm) = (machine("mbp", &[("KANNA_PLANNER_MOVE_EXIT", "given")]), machine("vm", &[]));
    pair(&mbp.daemon, &vm.daemon);
    let here = clone(&mbp);
    let (pane, session) = started(&mbp, &here);
    let _ = mbp.daemon.kanna_as(&pane, &["planner", "move", "vm"]);
    exited(&mut mbp);
    mbp.daemon.unset("KANNA_PLANNER_MOVE_EXIT");
    mbp.daemon.restart();
    within(60, "the planner to run on vm", &[&mbp, &vm], || runs(&vm, &session));
    within(20, "mbp to know it's gone", &[&mbp, &vm], || gone(&mbp, &here));
}
