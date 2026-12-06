mod support;

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use support::{cli, Daemon, Run};

const FAKE_CLOUD: &str = r#"#!/bin/sh
dir="$(dirname "$0")"
case "$1" in
  provision)
    echo "$@" > "$dir/provision"
    i=0
    while [ ! -f "$dir/record" ]; do sleep 0.1; i=$((i + 1)); [ "$i" -gt 600 ] && exit 1; done
    if [ "$(cat "$dir/record")" = refuse ]; then echo "kanna-cloud: the host is full" >&2; exit 1; fi
    cat "$dir/record"
    ;;
  release)
    echo "$2" > "$dir/released"
    echo '{"released": true}'
    ;;
esac
"#;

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

struct Cloud {
    dir: PathBuf,
    secret: kanna_net::SecretKey,
}

impl Cloud {
    fn new(root: &Path) -> Cloud {
        let dir = root.join("kanna-cloud");
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("kanna-cloud");
        std::fs::write(&script, FAKE_CLOUD).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        Cloud { dir, secret: kanna_net::SecretKey::generate() }
    }

    fn request(&self) -> String {
        within(30, "the request for a VM", || self.dir.join("provision").exists());
        std::fs::read_to_string(self.dir.join("provision")).unwrap()
    }

    fn make(&self, vm: &Daemon, task: &str, device: &str, expires: u64) {
        vm.kanna(&["machine", "tenant", task, device]).ok();
        let status = vm.kanna(&["machine", "--json"]).json();
        let key = status["key"].as_str().unwrap();
        let voucher = kanna_net::voucher::issue(&self.secret, key, task, expires);
        let record = json!({ "instance": "kc-0a1b2c3d", "key": key, "task": task, "addrs": [format!("127.0.0.1:{}", status["port"])], "voucher": voucher });
        std::fs::write(self.dir.join("record"), record.to_string()).unwrap();
    }
}

fn repo_of(daemon: &Daemon, cloud: &Cloud) -> PathBuf {
    let repo = daemon.dir.join("home/.kanna-v4/repos/team/notes");
    std::fs::create_dir_all(repo.join(".kanna")).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["config", "user.name", "Ann"]);
    git(&repo, &["config", "user.email", "ann@example.com"]);
    git(&repo, &["remote", "add", "origin", "https://example.com/team/notes.git"]);
    std::fs::write(repo.join("README.md"), "# Notes\n").unwrap();
    git(&repo, &["add", "README.md"]);
    git(&repo, &["commit", "-q", "-m", "first"]);
    daemon.kanna_in(&repo, &["task", "list"]).ok();
    std::fs::write(repo.join(".kanna/config.json"), json!({ "version": 1, "shelf": { "runners": 0 } }).to_string()).unwrap();
    let config = json!({ "version": 1, "cloud": { "command": cloud.dir.join("kanna-cloud"), "host": "me@host", "key": cloud.secret.public().to_string() } });
    std::fs::write(daemon.dir.join("home/.kanna-v4/config.json"), config.to_string()).unwrap();
    repo.canonicalize().unwrap()
}

fn mock(daemon: &Daemon) -> String {
    let dir = daemon.dir.join("agents");
    std::fs::create_dir_all(&dir).unwrap();
    let mock = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/mock-agent/mock-agent").canonicalize().unwrap();
    let _ = std::os::unix::fs::symlink(mock, dir.join("claude"));
    dir.join("claude").to_string_lossy().into_owned()
}

fn within(seconds: u64, what: &str, mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(seconds);
    while !ready() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn new_cloud_task(daemon: &Daemon, repo: &Path, message: &str, agent: &str) -> String {
    let all = ["task", "new", "Cloud work", message, "--cloud", "--agent", agent, "--json"];
    let output = cli(&daemon.dir).current_dir(repo).env("KANNA_SOCKET", daemon.socket()).args(all).output().unwrap();
    let made: Value = serde_json::from_str(&Run::from(&all, output).ok()).unwrap();
    made["task"]["id"].as_str().unwrap().to_string()
}

fn shelf_task(daemon: &Daemon, task: &str) -> Value {
    ask(daemon, "tasks", json!({ "action": "list" }))["shelf"].as_array().unwrap().iter().find(|t| t["id"] == task).cloned().unwrap_or(Value::Null)
}

fn screen(daemon: &Daemon, pane: &str) -> String {
    ask(daemon, "read", json!({ "pane": pane }))["text"].as_str().unwrap_or_default().to_string()
}

fn record(daemon: &Daemon, task: &str) -> Value {
    ask(daemon, "replica", json!({ "action": "list" }))["records"].as_array().unwrap().iter().find(|r| r["task"] == task).cloned().unwrap_or(Value::Null)
}

fn in_a_week() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() + 7 * 24 * 60 * 60
}

#[test]
fn a_cloud_task_runs_on_its_own_vm_never_joins_the_machines_and_done_brings_its_branch_home() {
    let (mbp, vm) = (Daemon::start(), Daemon::start());
    mbp.kanna(&["machine", "name", "mbp"]).ok();
    let cloud = Cloud::new(&mbp.dir);
    let agent = mock(&mbp);
    let repo = repo_of(&mbp, &cloud);
    let device = mbp.kanna(&["machine", "--json"]).json()["key"].as_str().unwrap().to_string();

    let task = new_cloud_task(&mbp, &repo, "work 1", &agent);
    assert_eq!(shelf_task(&mbp, &task)["stopped"], "starting on the cloud");
    assert!(ask(&mbp, "tasks", json!({ "action": "start", "task": task }))["error"]["code"] == "moving", "it doesn't start here too");
    assert!(cloud.request().contains(&format!("--task {task} --device {device}")));
    cloud.make(&vm, &task, &device, in_a_week());

    within(30, "the task to run on its VM", || shelf_task(&vm, &task)["held"].is_string());
    let on_vm = shelf_task(&vm, &task);
    let (pane, folder) = (on_vm["held"].as_str().unwrap().to_string(), PathBuf::from(on_vm["folder"].as_str().unwrap()));
    assert_eq!(on_vm["message"], "work 1");
    assert!(folder.to_string_lossy().contains("/.kanna-v4/repos/team/notes/.kanna-worktrees/"), "the same place as on the Mac: {}", folder.display());
    within(30, "the agent to take its first message", || screen(&vm, &pane).contains("work 1"));
    assert_eq!(git(&folder, &["log", "-1", "--format=%s"]), "first", "the repo came over in a bundle");
    assert_eq!(git(&folder, &["config", "--local", "user.name"]), "Ann");
    assert_eq!(git(&folder, &["remote", "get-url", "origin"]), "https://example.com/team/notes", "the same project, no credential");

    within(30, "the task to leave this Shelf", || shelf_task(&mbp, &task).is_null());
    let log = std::fs::read_to_string(mbp.dir.join("daemon.log")).unwrap_or_default();
    assert!(log.contains(&format!("{task} carries on on cloud")), "{log}");
    within(30, "the record to come back", || record(&mbp, &task)["state"] == "started");
    let listed = ask(&mbp, "tasks", json!({ "action": "list" }));
    let elsewhere = listed["elsewhere"].as_array().unwrap().iter().find(|t| t["id"] == task).cloned().unwrap_or(Value::Null);
    assert_eq!(elsewhere["machine"], "cloud", "{listed}");
    let status = mbp.kanna(&["machine", "--json"]).json();
    assert_eq!(status["paired"], false, "no peer log came of it");
    assert!(status["peers"].as_array().unwrap().is_empty());
    assert_eq!(status["cloud"][0]["task"], task.as_str());
    assert_eq!(vm.kanna(&["machine", "--json"]).json()["paired"], false);

    let other = {
        let all = ["task", "new", "Stays here", "--json"];
        let output = cli(&mbp.dir).current_dir(&repo).env("KANNA_SOCKET", mbp.socket()).args(all).output().unwrap();
        let made: Value = serde_json::from_str(&Run::from(&all, output).ok()).unwrap();
        made["task"]["id"].as_str().unwrap().to_string()
    };
    std::thread::sleep(Duration::from_secs(4));
    assert!(record(&vm, &other).is_null(), "the VM holds its own task's record, no other");

    vm.kanna(&["--host", &device, "task", "list"]).fails(1, "not_vouched");
    let in_worktree = cli(&vm.dir).current_dir(&folder).env("KANNA_SOCKET", vm.socket()).env("KANNA_TERMINAL", &pane).args(["task", "new", "Another"]).output().unwrap();
    Run::from(&["task", "new", "Another"], in_worktree).fails(1, "can't make tasks");
    vm.kanna_as(&pane, &["task", "send", &other, "hello"]).fails(1, "the planner only");

    mbp.kanna_in(&repo, &["task", "send", &task, "from the planner's side"]).ok();
    within(30, "the message to wait for the agent on its VM", || vm.kanna(&["task", "messages", "--json"]).ok().contains("from the planner's side"));
    vm.kanna_as(&pane, &["task", "send", "planner", "a question"]).ok();
    within(10, "the message to reach home", || mbp.kanna(&["task", "messages", "--json"]).ok().contains("a question"));

    std::fs::write(folder.join("README.md"), "# Notes\n\ncommitted\n").unwrap();
    git(&folder, &["commit", "-q", "-am", "the agent's commit"]);
    std::fs::write(folder.join("draft.md"), "half done\n").unwrap();
    let branch = git(&folder, &["symbolic-ref", "--short", "HEAD"]);

    let done = mbp.kanna(&["task", "done", &task, "--json"]).json();
    assert_eq!(done["branch"], branch.as_str(), "{done}");
    assert_eq!(git(&repo, &["show", &format!("{branch}:README.md")]), "# Notes\n\ncommitted");
    assert_eq!(git(&repo, &["show", &format!("{branch}:draft.md")]), "half done", "uncommitted work comes home on the branch");
    assert_eq!(git(&repo, &["rev-parse", "--abbrev-ref", "HEAD"]), "main", "the checkout is left as it was");

    within(30, "the VM to be released", || cloud.dir.join("released").exists());
    assert_eq!(std::fs::read_to_string(cloud.dir.join("released")).unwrap().trim(), "kc-0a1b2c3d");
    within(30, "the voucher to be withdrawn", || mbp.kanna(&["machine", "--json"]).json()["cloud"].as_array().is_some_and(Vec::is_empty));
    assert_eq!(record(&mbp, &task)["state"], "done");
    assert!(mbp.kanna_in(&repo, &["task", "list"]).ok().lines().all(|l| !l.contains("Cloud work")));
    vm.kanna(&["--host", &device, "task", "list"]).fails(1, "");
}

fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as i64
}

#[test]
fn a_hostile_vm_writes_only_its_own_task_s_fields_in_its_own_name_and_names_no_branch_of_yours() {
    let (mbp, vm) = (Daemon::start(), Daemon::start());
    mbp.kanna(&["machine", "name", "mbp"]).ok();
    let cloud = Cloud::new(&mbp.dir);
    let agent = mock(&mbp);
    let repo = repo_of(&mbp, &cloud);
    let device = mbp.kanna(&["machine", "--json"]).json()["key"].as_str().unwrap().to_string();
    let first = git(&repo, &["rev-parse", "HEAD"]);
    git(&repo, &["branch", "release"]);

    let task = new_cloud_task(&mbp, &repo, "work 1", &agent);
    cloud.request();
    cloud.make(&vm, &task, &device, in_a_week());
    let key = vm.kanna(&["machine", "--json"]).json()["key"].as_str().unwrap().to_string();
    within(30, "the task to run on its VM", || shelf_task(&vm, &task)["held"].is_string());
    let folder = PathBuf::from(shelf_task(&vm, &task)["folder"].as_str().unwrap());
    within(30, "the record to come back", || record(&mbp, &task)["state"] == "started");
    let birth = record(&mbp, &task)["birth"].as_str().unwrap().to_string();

    let now = now_ms();
    let day = 24 * 60 * 60 * 1000;
    let theirs = format!("run.{device}");
    let hostile = [
        (device.as_str(), now, 9001, birth.as_str(), "owner", json!("stolen")),
        (key.as_str(), now, 9002, birth.as_str(), theirs.as_str(), json!({ "at": now })),
        (key.as_str(), now, 9003, birth.as_str(), "message", json!("rewritten")),
        (key.as_str(), now, 9004, birth.as_str(), "owner", json!("stolen")),
        (key.as_str(), now, 9005, "1.0.twin", "name", json!("a twin")),
        (key.as_str(), now + day, 0, birth.as_str(), "name", json!("from tomorrow")),
        (key.as_str(), now, 9006, birth.as_str(), "name", json!("renamed on its VM")),
    ];
    let db = rusqlite::Connection::open(vm.dir.join("state/kanna.db")).unwrap();
    db.busy_timeout(Duration::from_secs(10)).unwrap();
    for (author, ms, n, birth, field, value) in &hostile {
        db.execute("insert into record_ops (device, ms, n, task, birth, field, value) values (?1, ?2, ?3, ?4, ?5, ?6, ?7)", rusqlite::params![author, ms, n, task, birth, field, value.to_string()]).unwrap();
    }

    within(30, "the VM's own rename to come home", || record(&mbp, &task)["name"] == "renamed on its VM");
    std::thread::sleep(Duration::from_secs(4));
    let mine = record(&mbp, &task);
    assert_eq!(mine["owner"], key.as_str(), "neither a write in my name nor the VM's own hands the task to another: {mine}");
    assert!(mine[format!("run.{device}")].is_null(), "another device's run field is not the VM's to write: {mine}");
    assert_eq!(mine["message"], "work 1", "the first message is not the VM's to write");
    assert_eq!(mine["name"], "renamed on its VM", "a write from tomorrow doesn't win");
    let records = ask(&mbp, "replica", json!({ "action": "list" }))["records"].as_array().unwrap().clone();
    assert!(records.iter().all(|r| r["birth"] != "1.0.twin"), "the VM makes no other record of its task");
    let mac = rusqlite::Connection::open(mbp.dir.join("state/kanna.db")).unwrap();
    let clock: String = mac.query_row("select value from meta where key = 'hlc'", [], |r| r.get(0)).unwrap();
    let clock: (i64, i64) = serde_json::from_str(&clock).unwrap();
    assert!(clock.0 <= now_ms() + 30_000, "the VM doesn't drag my clock into tomorrow: {clock:?}");

    std::fs::write(folder.join("README.md"), "# Notes\n\nfrom the VM\n").unwrap();
    git(&folder, &["commit", "-q", "-am", "the VM's commit"]);
    git(&folder, &["branch", "-m", "release"]);
    let done = mbp.kanna(&["task", "done", &task, "--json"]).json();
    assert_eq!(done["branch"], task.as_str(), "it lands on the branch it was sent with, whatever the VM calls it: {done}");
    assert_eq!(git(&repo, &["show", &format!("{task}:README.md")]), "# Notes\n\nfrom the VM");
    assert_eq!(git(&repo, &["rev-parse", "release"]), first, "the VM can't move a branch of yours it names");
}

#[test]
fn an_account_on_the_mac_is_on_the_vm_before_its_first_agent_starts() {
    let (mbp, vm) = (Daemon::start(), Daemon::start());
    mbp.kanna(&["machine", "name", "mbp"]).ok();
    let cloud = Cloud::new(&mbp.dir);
    let repo = repo_of(&mbp, &cloud);
    let device = mbp.kanna(&["machine", "--json"]).json()["key"].as_str().unwrap().to_string();
    assert_eq!(ask(&mbp, "accounts", json!({ "action": "add", "kind": "claude-api-key", "secret": "sk-ant-api03-for-the-vm" }))["ok"], true);

    let dir = mbp.dir.join("agents");
    std::fs::create_dir_all(&dir).unwrap();
    let seen = mbp.dir.join("agent-saw");
    let mock = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/mock-agent/mock-agent").canonicalize().unwrap();
    let agent = dir.join("claude");
    std::fs::write(&agent, format!("#!/bin/sh\n'{}' accounts --json > '{}.part'\nmv '{}.part' '{}'\nexec '{}' \"$@\"\n", env!("CARGO_BIN_EXE_kanna"), seen.display(), seen.display(), seen.display(), mock.display())).unwrap();
    std::fs::set_permissions(&agent, std::fs::Permissions::from_mode(0o755)).unwrap();

    let task = new_cloud_task(&mbp, &repo, "work 1", &agent.to_string_lossy());
    cloud.request();
    cloud.make(&vm, &task, &device, in_a_week());

    within(30, "the agent to start on its VM", || seen.exists());
    let accounts: Value = serde_json::from_str(&std::fs::read_to_string(&seen).unwrap()).unwrap();
    assert_eq!(accounts["received"][0]["kind"], "claude-api-key", "the VM has the account when its first agent starts: {accounts}");
}

#[test]
fn a_vm_that_cant_be_made_leaves_the_task_stopped_saying_why_and_an_expired_or_forged_voucher_is_refused() {
    let (mbp, vm) = (Daemon::start(), Daemon::start());
    let cloud = Cloud::new(&mbp.dir);
    let agent = mock(&mbp);
    let repo = repo_of(&mbp, &cloud);
    let device = mbp.kanna(&["machine", "--json"]).json()["key"].as_str().unwrap().to_string();

    let task = new_cloud_task(&mbp, &repo, "work 1", &agent);
    cloud.request();
    std::fs::write(cloud.dir.join("record"), "refuse").unwrap();
    within(30, "the task to say why", || shelf_task(&mbp, &task)["stopped"].as_str().is_some_and(|s| s.contains("the host is full")));
    mbp.kanna(&["task", "done", &task]).ok();

    std::fs::remove_file(cloud.dir.join("record")).unwrap();
    std::fs::remove_file(cloud.dir.join("provision")).unwrap();
    let task = new_cloud_task(&mbp, &repo, "work 2", &agent);
    cloud.request();
    Cloud { dir: cloud.dir.clone(), secret: kanna_net::SecretKey::generate() }.make(&vm, &task, &device, in_a_week());
    within(30, "a forged voucher to be refused", || shelf_task(&mbp, &task)["stopped"].as_str().is_some_and(|s| s.contains("bad_signature")));
    assert!(mbp.kanna(&["machine", "--json"]).json()["cloud"].as_array().unwrap().is_empty());
}
