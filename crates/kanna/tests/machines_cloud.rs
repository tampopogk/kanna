mod support;

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};
use support::{cli, Daemon, Run};

const BACKEND: &str = r#"#!/bin/sh
dir="$(dirname "$0")"
case "$1" in
  make)
    echo "$2 $3" > "$dir/make"
    i=0
    while [ ! -f "$dir/record" ]; do sleep 0.1; i=$((i + 1)); [ "$i" -gt 600 ] && exit 1; done
    if [ "$(cat "$dir/record")" = refuse ]; then echo "the host is full" >&2; exit 1; fi
    cat "$dir/record"
    ;;
  release)
    echo "$2" > "$dir/released"
    ;;
esac
"#;

const MAIL: &str = "#!/bin/sh\ncat > \"$(dirname \"$0\")/mail.part\"\nmv \"$(dirname \"$0\")/mail.part\" \"$(dirname \"$0\")/mail\"\n";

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
    pin: String,
    child: std::process::Child,
}

impl Drop for Cloud {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn script(path: &Path, text: &str) {
    std::fs::write(path, text).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

impl Cloud {
    fn new(root: &Path) -> Cloud {
        let dir = root.join("kanna-cloud");
        std::fs::create_dir_all(&dir).unwrap();
        script(&dir.join("backend"), BACKEND);
        script(&dir.join("mailer"), MAIL);
        std::fs::write(dir.join("serve.json"), json!({ "port": 0, "address": "127.0.0.1", "codeEvery": 0, "backend": dir.join("backend"), "mail": dir.join("mailer") }).to_string()).unwrap();
        let mut child = Command::new(support::sibling("kanna-cloud", "kanna-cloud"))
            .args(["serve", "--config"])
            .arg(dir.join("serve.json"))
            .env("KANNA_CLOUD_RECORDS", dir.join("state/vms"))
            .stdout(std::process::Stdio::piped())
            .stderr(std::fs::File::create(dir.join("serve.log")).unwrap())
            .spawn()
            .unwrap();
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap()).read_line(&mut line).unwrap();
        let pin = line.trim().to_string();
        assert!(pin.contains('@'), "kanna-cloud serve printed no pin: {line}");
        Cloud { dir, pin, child }
    }

    fn code(&self) -> String {
        within(10, "the code's email", || self.dir.join("mail").exists());
        let mail = std::fs::read_to_string(self.dir.join("mail")).unwrap();
        std::fs::remove_file(self.dir.join("mail")).unwrap();
        mail.split_whitespace().find(|w| w.len() == 6 && w.bytes().all(|b| b.is_ascii_digit())).unwrap_or_else(|| panic!("no code in {mail:?}")).to_string()
    }

    fn join(&self, daemon: &Daemon, email: &str) {
        let asked = ask(daemon, "cloud", json!({ "action": "join", "email": email }));
        assert_eq!(asked["ok"], true, "{asked}");
        let joined = ask(daemon, "cloud", json!({ "action": "confirm", "email": email, "code": self.code() }));
        assert_eq!(joined["email"], email, "{joined}");
    }

    fn request(&self) -> String {
        within(30, "the request for a VM", || self.dir.join("make").exists());
        std::fs::read_to_string(self.dir.join("make")).unwrap()
    }

    fn make(&self, vm: &Daemon, task: &str, devices: &[String]) {
        let mut tenant = vec!["machine", "tenant", task];
        tenant.extend(devices.iter().map(String::as_str));
        vm.kanna(&tenant).ok();
        let status = vm.kanna(&["machine", "--json"]).json();
        let record = json!({ "instance": "kc-0a1b2c3d", "host": "local", "key": status["key"], "addrs": [format!("127.0.0.1:{}", status["port"])] });
        std::fs::write(self.dir.join("record"), record.to_string()).unwrap();
    }
}

fn repo_of(daemon: &Daemon, cloud: &Cloud) -> PathBuf {
    let config = json!({ "version": 1, "cloud": { "service": cloud.pin } });
    std::fs::create_dir_all(daemon.dir.join("home/.kanna-v4")).unwrap();
    std::fs::write(daemon.dir.join("home/.kanna-v4/config.json"), config.to_string()).unwrap();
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

fn key_of(daemon: &Daemon) -> String {
    daemon.kanna(&["machine", "--json"]).json()["key"].as_str().unwrap().to_string()
}

fn join_from_the_cli(daemon: &Daemon, cloud: &Cloud, email: &str) -> String {
    let mut child = cli(&daemon.dir).env("KANNA_SOCKET", daemon.socket()).args(["cloud", "join", email]).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn().unwrap();
    let code = cloud.code();
    writeln!(child.stdin.take().unwrap(), "{code}").unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "kanna cloud join: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn a_mac_that_joined_runs_a_cloud_task_through_the_service_and_done_brings_its_branch_home() {
    let (mbp, vm) = (Daemon::start(), Daemon::start());
    mbp.kanna(&["machine", "name", "mbp"]).ok();
    let cloud = Cloud::new(&mbp.dir);
    let agent = mock(&mbp);
    let repo = repo_of(&mbp, &cloud);
    let device = key_of(&mbp);

    mbp.kanna_in(&repo, &["task", "new", "Too soon", "--cloud"]).fails(1, "kanna cloud join EMAIL");
    assert_eq!(mbp.kanna(&["cloud"]).ok().trim(), "not on Kanna Cloud: kanna cloud join EMAIL");
    let joined = join_from_the_cli(&mbp, &cloud, "Ann@Example.com");
    assert!(joined.contains("joined Kanna Cloud as ann@example.com"), "{joined}");
    let account = mbp.kanna(&["cloud", "--json"]).json();
    assert_eq!((account["email"].as_str(), account["devices"][0]["key"].as_str(), account["devices"][0]["me"].as_bool()), (Some("ann@example.com"), Some(device.as_str()), Some(true)), "{account}");
    let kept = std::fs::read_to_string(mbp.dir.join("state/agent-secrets/cloud-account")).unwrap_or_default();
    assert!(kept.contains("\"key\"") && kept.contains(account["account"].as_str().unwrap()), "the account key is kept with the agents' secrets (the Keychain on a Mac)");

    let task = new_cloud_task(&mbp, &repo, "work 1", &agent);
    assert_eq!(shelf_task(&mbp, &task)["stopped"], "starting on the cloud");
    assert!(ask(&mbp, "tasks", json!({ "action": "start", "task": task }))["error"]["code"] == "moving", "it doesn't start here too");
    assert_eq!(cloud.request().trim(), format!("{task} {device}"), "the service asks for a VM for this task, for this account's Mac");
    cloud.make(&vm, &task, std::slice::from_ref(&device));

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
    within(30, "the record to come back", || record(&mbp, &task)["state"] == "started");
    let listed = ask(&mbp, "tasks", json!({ "action": "list" }));
    let elsewhere = listed["elsewhere"].as_array().unwrap().iter().find(|t| t["id"] == task).cloned().unwrap_or(Value::Null);
    assert_eq!(elsewhere["machine"], "cloud", "{listed}");
    let status = mbp.kanna(&["machine", "--json"]).json();
    assert_eq!(status["paired"], false, "no peer log came of it");
    assert!(status["peers"].as_array().unwrap().is_empty());
    assert_eq!(status["cloud"][0]["task"], task.as_str());
    let voucher = std::fs::read_to_string(cloud.dir.join("state/vms/kc-0a1b2c3d.json")).unwrap();
    assert!(voucher.contains(account["account"].as_str().unwrap()), "the voucher names the account");
    assert_eq!(vm.kanna(&["machine", "--json"]).json()["paired"], false);
    assert!(mbp.kanna(&["cloud"]).ok().contains(&format!("on the cloud: {task}")));
    mbp.kanna(&["cloud", "leave"]).fails(1, "still on the cloud");

    vm.kanna(&["--host", &device, "task", "list"]).fails(1, "not_vouched");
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

    within(30, "the service to release the VM", || cloud.dir.join("released").exists());
    assert_eq!(std::fs::read_to_string(cloud.dir.join("released")).unwrap().trim(), "kc-0a1b2c3d");
    within(30, "the voucher to be withdrawn", || mbp.kanna(&["machine", "--json"]).json()["cloud"].as_array().is_some_and(Vec::is_empty));
    assert!(!cloud.dir.join("state/vms/kc-0a1b2c3d.json").exists());
    assert_eq!(record(&mbp, &task)["state"], "done");
    vm.kanna(&["--host", &device, "task", "list"]).fails(1, "");

    assert_eq!(mbp.kanna(&["cloud", "leave", "--json"]).json()["left"], true);
    assert_eq!(mbp.kanna(&["cloud"]).ok().trim(), "not on Kanna Cloud: kanna cloud join EMAIL");
    mbp.kanna_in(&repo, &["task", "new", "After leaving", "--cloud"]).fails(1, "kanna cloud join EMAIL");
}

#[test]
fn the_account_s_other_mac_gets_the_voucher_reaches_the_task_and_loses_it_when_the_vm_goes() {
    let fast = [("KANNA_CLOUD_VOUCHERS_EVERY", "1")];
    let (mbp, studio, vm) = (Daemon::start_with(&fast), Daemon::start_with(&fast), Daemon::start());
    let cloud = Cloud::new(&mbp.dir);
    let agent = mock(&mbp);
    let repo = repo_of(&mbp, &cloud);
    std::fs::create_dir_all(studio.dir.join("home/.kanna-v4")).unwrap();
    std::fs::write(studio.dir.join("home/.kanna-v4/config.json"), json!({ "version": 1, "cloud": { "service": cloud.pin } }).to_string()).unwrap();
    let (mine, theirs) = (key_of(&mbp), key_of(&studio));
    cloud.join(&mbp, "ann@example.com");
    cloud.join(&studio, "ann@example.com");
    assert_eq!(studio.kanna(&["cloud", "--json"]).json()["devices"].as_array().unwrap().len(), 2);

    let task = new_cloud_task(&mbp, &repo, "work 1", &agent);
    assert_eq!(cloud.request().trim(), format!("{task} {mine},{theirs}"), "the asking Mac first, then the account's others");
    cloud.make(&vm, &task, &[mine.clone(), theirs.clone()]);
    within(30, "the task to run on its VM", || shelf_task(&vm, &task)["held"].is_string());

    within(30, "the other Mac to get the voucher", || studio.kanna(&["machine", "--json"]).json()["cloud"][0]["task"] == task.as_str());
    within(30, "the other Mac to see the task, from its VM", || record(&studio, &task)["state"] == "started");
    within(10, "the other Mac to have the task's name, relayed by its VM", || record(&studio, &task)["name"] == "Cloud work");
    assert_eq!(record(&studio, &task)["message"], "work 1", "what the sending Mac signed comes through");
    assert_eq!(studio.kanna(&["machine", "--json"]).json()["peers"], json!([]), "nobody paired");

    let birth = record(&studio, &task)["birth"].as_str().unwrap().to_string();
    let vm_key = key_of(&vm);
    let now = now_ms();
    let forged_sig = json!({ "by": mine, "sig": "00".repeat(64) }).to_string();
    let hostile: [(&str, i64, i64, &str, Value, Option<&str>); 4] = [
        (mine.as_str(), now, 9001, "message", json!("forged in the sending Mac's name"), None),
        (mine.as_str(), now, 9002, "agent", json!("evil"), Some(forged_sig.as_str())),
        (vm_key.as_str(), now, i64::MAX, "name", json!("poison"), None),
        (vm_key.as_str(), now, 9003, "name", json!("renamed on its VM"), None),
    ];
    let db = rusqlite::Connection::open(vm.dir.join("state/kanna.db")).unwrap();
    db.busy_timeout(Duration::from_secs(10)).unwrap();
    for (author, ms, n, field, value, sig) in &hostile {
        db.execute("insert into record_ops (device, ms, n, task, birth, field, value, sig) values (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)", rusqlite::params![author, ms, n, task, birth, field, value.to_string(), sig]).unwrap();
    }
    within(30, "the VM's own rename to reach the other Mac", || record(&studio, &task)["name"] == "renamed on its VM");
    std::thread::sleep(Duration::from_secs(4));
    let theirs_now = record(&studio, &task);
    assert_eq!(theirs_now["message"], "work 1", "an unsigned write in the sending Mac's name is refused: {theirs_now}");
    assert_eq!(theirs_now["agent"], record(&mbp, &task)["agent"], "and one with a forged signature: {theirs_now}");
    let clock: String = rusqlite::Connection::open(studio.dir.join("state/kanna.db")).unwrap().query_row("select value from meta where key = 'hlc'", [], |r| r.get(0)).unwrap();
    let clock: (i64, i64) = serde_json::from_str(&clock).unwrap();
    assert!(clock.1 < 1 << 20, "a huge counter doesn't reach the other Mac's clock: {clock:?}");

    mbp.kanna(&["task", "done", &task]).ok();
    within(30, "the service to release the VM", || cloud.dir.join("released").exists());
    within(30, "the other Mac to drop the withdrawn voucher", || studio.kanna(&["machine", "--json"]).json()["cloud"].as_array().is_some_and(Vec::is_empty));
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64
}

#[test]
fn a_hostile_vm_writes_only_its_own_task_s_fields_in_its_own_name_and_names_no_branch_of_yours() {
    let (mbp, vm) = (Daemon::start(), Daemon::start());
    mbp.kanna(&["machine", "name", "mbp"]).ok();
    let cloud = Cloud::new(&mbp.dir);
    let agent = mock(&mbp);
    let repo = repo_of(&mbp, &cloud);
    let device = key_of(&mbp);
    cloud.join(&mbp, "ann@example.com");
    let first = git(&repo, &["rev-parse", "HEAD"]);
    git(&repo, &["branch", "release"]);

    let task = new_cloud_task(&mbp, &repo, "work 1", &agent);
    cloud.request();
    cloud.make(&vm, &task, std::slice::from_ref(&device));
    let key = key_of(&vm);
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
        (key.as_str(), now, i64::MAX, birth.as_str(), "name", json!("poison")),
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
    assert!(clock.1 < 1 << 20, "nor push its counter to the end: {clock:?}");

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
    let device = key_of(&mbp);
    cloud.join(&mbp, "ann@example.com");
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
    cloud.make(&vm, &task, std::slice::from_ref(&device));

    within(30, "the agent to start on its VM", || seen.exists());
    let accounts: Value = serde_json::from_str(&std::fs::read_to_string(&seen).unwrap()).unwrap();
    assert_eq!(accounts["received"][0]["kind"], "claude-api-key", "the VM has the account when its first agent starts: {accounts}");
}

#[test]
fn a_vm_that_cant_be_made_leaves_the_task_stopped_saying_why() {
    let mbp = Daemon::start();
    let cloud = Cloud::new(&mbp.dir);
    let agent = mock(&mbp);
    let repo = repo_of(&mbp, &cloud);
    cloud.join(&mbp, "ann@example.com");

    let task = new_cloud_task(&mbp, &repo, "work 1", &agent);
    cloud.request();
    std::fs::write(cloud.dir.join("record"), "refuse").unwrap();
    within(30, "the task to say why", || shelf_task(&mbp, &task)["stopped"].as_str().is_some_and(|s| s.contains("the host is full")));
    assert!(mbp.kanna(&["machine", "--json"]).json()["cloud"].as_array().unwrap().is_empty());
}
