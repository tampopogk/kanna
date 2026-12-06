use super::moving::{valid_branch, OUT};
use super::*;
use crate::replica::Vm;
use crate::transfer::{self, CloudVm, Saved};
use std::process::Stdio;

pub(super) const CLOUD: &str = "cloud";

const FORWARDED: &[&str] = &["start", "stop", "pick", "shelve", "activate", "park", "name", "messages", "show", "edit"];

const SEND_GIVES_UP: Duration = Duration::from_secs(120);
const SUPPLY_TRIES: usize = 3;
const SUPPLY_PAUSE: Duration = Duration::from_secs(2);

const RELEASE_AGAIN: Duration = Duration::from_secs(30);

pub(super) const VM_SKEW: Duration = Duration::from_secs(30);

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Settings {
    pub(super) command: String,
    pub(super) host: String,
    pub(super) key: String,
    pub(super) tarball: Option<String>,
    pub(super) agents: Option<String>,
}

fn supply_accounts(supply: &Supply, key: &str) -> Result<(), String> {
    let mut supplied = supply(key);
    for _ in 1..SUPPLY_TRIES {
        if supplied.is_ok() {
            break;
        }
        std::thread::sleep(SUPPLY_PAUSE);
        supplied = supply(key);
    }
    supplied
}

pub(super) fn settings(files: &[PathBuf]) -> Option<Settings> {
    let mine = files.last().map(std::slice::from_ref)?;
    let text = |key: &str| configured(mine, "cloud", key, |v| v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from), "text");
    Some(Settings { command: text("command").unwrap_or_else(|| "kanna-cloud".into()), host: text("host")?, key: text("key")?, tarball: text("tarball"), agents: text("agents") })
}

impl Settings {
    fn provision(&self, task: &str, device: &str) -> Vec<String> {
        let mut args: Vec<String> = ["provision", &self.host, "--for", task, "--task", task, "--device", device, "--json"].map(String::from).to_vec();
        if let Some(tarball) = &self.tarball {
            args.extend(["--tarball".into(), tarball.clone()]);
        }
        if let Some(agents) = &self.agents {
            args.extend(["--agents".into(), agents.clone()]);
        }
        args
    }
}

fn log_of(state: &Path, task: &str) -> PathBuf {
    state.join("transfers").join(format!("{task}.cloud.log"))
}

fn run_cloud(command: &str, args: &[String], log: &Path) -> Result<Value, String> {
    let stderr = fs::OpenOptions::new().create(true).append(true).open(log).map_err(|e| format!("can't write {}: {e}", log.display()))?;
    let out = Command::new(command).args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(stderr).output().map_err(|e| format!("can't run {command}: {e}"))?;
    if !out.status.success() {
        let said = fs::read_to_string(log).unwrap_or_default();
        return Err(said.lines().rev().find(|l| l.starts_with("kanna-cloud:")).unwrap_or("kanna-cloud failed").to_string());
    }
    let text = String::from_utf8_lossy(&out.stdout);
    text.lines().rev().find_map(|line| serde_json::from_str::<Value>(line).ok().filter(Value::is_object)).ok_or_else(|| format!("{command} printed no record"))
}

fn origin_of(project: &str) -> Option<String> {
    project.strip_prefix("url:").map(|place| format!("https://{place}"))
}

fn clone_name(name: &str) -> Option<&str> {
    (!name.is_empty() && name.len() <= 100 && !name.starts_with('.') && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))).then_some(name)
}

fn place_of(repo: &str) -> Option<String> {
    let mut parts = Path::new(repo).components().rev().take(2).map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>();
    parts.reverse();
    Some(parts.join("/")).filter(|place| valid_place(place))
}

fn valid_place(place: &str) -> bool {
    let parts: Vec<&str> = place.split('/').collect();
    parts.len() == 2 && parts.iter().all(|part| clone_name(part).is_some())
}

pub(super) struct Homeward {
    entry: Entry,
    id: String,
    home: String,
    responder: Responder,
}

pub(super) struct Landing {
    task: String,
    responder: Responder,
}

impl Tasks {
    pub(super) fn add_cloud(self: &Rc<Self>, mut args: Value, responder: Responder) {
        let Some(repo) = string(&args, "repo").map(String::from) else { return responder.reply(Err(bad("a task needs its repo"))) };
        let Some(found) = settings(&config_files(Path::new(&repo))) else {
            return responder.reply(Err(KmuxError::new("no_cloud", "Kanna Cloud isn't set up here: cloud.host and cloud.key in your config name the host and Cloud's key")));
        };
        if args.get("after").and_then(Value::as_array).is_some_and(|a| !a.is_empty()) {
            return responder.reply(Err(bad("a Cloud task starts at once, so it can't wait for others (--after)")));
        }
        let me = self.machines().me.key;
        if me.is_empty() {
            return responder.reply(Err(KmuxError::new("unavailable", "this daemon has no endpoint")));
        }
        args["on"] = json!([CLOUD]);
        self.adding_then(args, move |this, made| {
            if let Some(id) = made.as_ref().ok().and_then(|made| made.get("task")).and_then(|task| string(task, "id")) {
                let entry = this.entries.borrow().iter().find(|e| e.id == id).cloned();
                if let Some(entry) = entry {
                    this.start_cloud(entry, found, me);
                }
            }
            responder.reply(made);
        });
    }

    fn start_cloud(self: &Rc<Self>, entry: Entry, found: Settings, device: String) {
        let id = format!("{}-{}", entry.id, replica::wall());
        let doc = json!({
            "cloud": true,
            "fresh": true,
            "task": entry.id,
            "birth": opt(entry.birth.as_deref()),
            "name": opt(entry.name.as_deref()),
            "message": opt(entry.message.as_deref()),
            "by": opt(entry.by.as_deref()),
            "madeAt": num(entry.made_at),
            "agent": entry.agent,
            "on": entry.on,
            "project": opt(identity(&entry.repo).as_deref()),
            "repo": entry.repo,
            "place": place_of(&entry.repo),
            "to": CLOUD,
        });
        let saved = Saved { id: id.clone(), task: entry.id.clone(), role: OUT.into(), peer: String::new(), state: "provisioning".into(), doc };
        if let Err(error) = self.db.atomically(|conn| transfer::save(conn, &saved)) {
            log!("kanna-daemon: couldn't save that {} starts on the cloud: {error}", entry.id);
        }
        self.alter(&entry.id, Change::new("provisioning").by(Some("daemon")), |e| e.stopped = Some("starting on the cloud".into()));
        let token = self.next.get() + 1;
        self.next.set(token);
        self.asked.borrow_mut().insert(token, Asked::Provisioned(id.clone()));
        let (events, outbox, state) = (self.events.clone(), transfer::outbox(&self.state), self.state.clone());
        let (task, repo) = (entry.id, entry.repo);
        std::thread::spawn(move || {
            let made = (|| {
                fs::create_dir_all(&outbox).map_err(|e| format!("can't make {}: {e}", outbox.display()))?;
                let (default, base) = transfer::seed(Path::new(&repo), &outbox.join(format!("{id}.bin")))?;
                let record = run_cloud(&found.command, &found.provision(&task, &device), &log_of(&state, &task))?;
                let name = |key: &str| git(Path::new(&repo), &["config", key]).unwrap_or_default();
                Ok(json!({ "record": record, "default": default, "base": base, "author": { "name": name("user.name"), "email": name("user.email") }, "pinned": found.key }))
            })();
            let _ = events.send(Event::Replica { token, reply: made });
        });
    }

    pub(super) fn provisioned(self: &Rc<Self>, id: String, reply: Result<Value, String>) {
        let Some(mut saved) = transfer::saved(&self.db, &id) else { return };
        let task = saved.task.clone();
        let vouched = reply.and_then(|made| {
            let record = &made["record"];
            let addrs = strings(record, "addrs");
            let name = format!("cloud-{}", task.trim_start_matches(db::TASK));
            let key = match self.vouch.borrow().as_ref() {
                Some(vouch) => vouch(string(&made, "pinned").unwrap_or_default(), &record["voucher"], &name, &addrs)?,
                None => return Err("this daemon has no endpoint".to_string()),
            };
            if string(record, "key") != Some(key.as_str()) {
                return Err(format!("the voucher is for another VM, not {}", string(record, "instance").unwrap_or("this one")));
            }
            Ok((made, key))
        });
        let (made, key) = match vouched {
            Ok(vouched) => vouched,
            Err(why) => return self.cloud_failed(saved, &why),
        };
        let instance = made["record"]["instance"].as_str().unwrap_or_default().to_string();
        let base = string(&made, "base").unwrap_or_default().to_string();
        for (field, value) in [("branch", json!(task)), ("base", json!(base)), ("pre", json!(base)), ("wip", json!(base)), ("default", made["default"].clone()), ("author", made["author"].clone()), ("handoff", json!(""))] {
            saved.doc[field] = value;
        }
        saved.peer = key.clone();
        saved.state = "sending".into();
        let row = CloudVm {
            task: task.clone(),
            vm: key.clone(),
            state: "sending".into(),
            doc: json!({ "instance": instance, "repo": saved.doc["repo"], "birth": saved.doc["birth"], "project": saved.doc["project"], "branch": task, "since": replica::wall() }),
        };
        let birth = saved.text("birth").unwrap_or_default().to_string();
        let handed = self.replica.borrow_mut().hand(&self.db, &task, &birth, &key, |conn| {
            transfer::save(conn, &saved)?;
            transfer::save_vm(conn, &row)
        });
        if let Err(why) = handed {
            return self.cloud_failed(saved, &why);
        }
        log!("kanna-daemon: {task} goes to its VM");
        self.sync_at.set(Instant::now());
        let token = self.next.get() + 1;
        self.next.set(token);
        self.asked.borrow_mut().insert(token, Asked::Supplied(saved.id.clone()));
        let (events, supply) = (self.events.clone(), self.supply.borrow().clone());
        std::thread::spawn(move || {
            match supply.map(|supply| supply_accounts(&supply, &key)) {
                Some(Ok(())) => eprintln!("kanna-daemon: {task}'s VM has your agent accounts"),
                Some(Err(why)) => eprintln!("kanna-daemon: {task} goes to its VM without your agent accounts: {why}"),
                None => {}
            }
            let _ = events.send(Event::Replica { token, reply: Ok(Value::Null) });
        });
    }

    pub(super) fn supplied(self: &Rc<Self>, id: String) {
        if let Some(saved) = transfer::saved(&self.db, &id) {
            self.send_transfer(saved, None);
        }
    }

    fn cloud_failed(&self, mut saved: Saved, why: &str) {
        log!("kanna-daemon: {} didn't start on the cloud: {why}", saved.task);
        saved.state = "failed".into();
        saved.doc["why"] = json!(why);
        let _ = self.db.atomically(|conn| transfer::save(conn, &saved));
        let _ = fs::remove_file(transfer::outbox(&self.state).join(format!("{}.bin", saved.id)));
        self.alter(&saved.task, Change::new("stopped").by(Some("daemon")).with("why", json!(why)), |e| e.stopped = Some(format!("didn't start on the cloud: {why}")));
    }

    pub(super) fn forget_provisioning(&self) {
        for saved in transfer::under_way(&self.db, OUT).into_iter().filter(|s| s.state == "provisioning") {
            self.cloud_failed(saved, "Kanna stopped while its VM was being made (kanna-cloud list shows it)");
        }
    }

    pub(super) fn cloud_running(&self, saved: &Saved) {
        if let Some(mut row) = transfer::vm_of(&self.db, &saved.task) {
            row.state = "running".into();
            let _ = self.db.atomically(|conn| transfer::save_vm(conn, &row));
        }
    }

    pub(super) fn cloud_gives_up(&self, saved: &Saved) -> bool {
        let since = transfer::vm_of(&self.db, &saved.task).and_then(|row| row.doc["since"].as_i64());
        saved.doc["cloud"] == true && since.is_some_and(|since| replica::wall() - since > SEND_GIVES_UP.as_millis() as i64)
    }

    pub(super) fn cloud_called_off(&self, saved: &Saved) {
        if saved.doc["cloud"] == true {
            if let Some(row) = transfer::vm_of(&self.db, &saved.task) {
                self.release_vm(row);
            }
        }
    }

    pub(super) fn sync_vms(&self) {
        let machines = self.machines();
        let now = Instant::now();
        let vector = self.replica.borrow().vector();
        for vm in &machines.vms {
            if self.syncing.borrow().contains(&vm.key) || self.is_away(&vm.key, now) {
                continue;
            }
            let scoped: Map = [machines.me.key.as_str(), vm.key.as_str()].iter().filter_map(|device| vector.get(*device).map(|v| (device.to_string(), v.clone()))).collect();
            self.syncing.borrow_mut().insert(vm.key.clone());
            self.send_to(&vm.key, json!({ "action": "sync", "vector": scoped }), Asked::Sync(vm.key.clone()));
        }
    }

    pub(super) fn what_its_vm_may_write(&self, ops: Vec<Op>, vm: &Vm) -> Vec<Op> {
        let Some(row) = transfer::vm_of(&self.db, &vm.task).filter(|row| ["sending", "running"].contains(&row.state.as_str())) else { return vec![] };
        let birth = string(&row.doc, "birth").unwrap_or_default();
        let now = replica::wall();
        ops.into_iter().filter(|op| its_vm_may_write(op, vm, birth, now)).collect()
    }

    pub(super) fn route(self: &Rc<Self>, args: &Value, responder: Responder) -> Option<Responder> {
        let action = string(args, "action").unwrap_or_default();
        let machines = self.machines();
        if let Some(tenancy) = &machines.tenant {
            let to = string(args, "to").unwrap_or_default();
            return match action {
                "new" => {
                    responder.reply(Err(KmuxError::new("cloud", "a Cloud task can't make tasks: ask the planner (kanna task send planner TEXT)")));
                    None
                }
                "send" if to == PLANNER => {
                    let args = json!({ "action": "message", "task": tenancy.task, "to": PLANNER, "text": string(args, "text").unwrap_or_default() });
                    self.send_to(&tenancy.home, args, Asked::Forward(responder));
                    None
                }
                "send" if self.resolve(to).ok().flatten().as_deref() != Some(tenancy.task.as_str()) => {
                    responder.reply(Err(KmuxError::new("cloud", "a Cloud task's messages go to the planner only")));
                    None
                }
                _ => Some(responder),
            };
        }
        if action == "send" {
            let to = string(args, "to").unwrap_or_default();
            let id = self.resolve(to).ok().flatten().unwrap_or_default();
            if let Some(vm) = machines.vm_of(&id) {
                let text = string(args, "text").unwrap_or_default();
                let (from, _) = self.sender(args);
                self.send_to(&vm.key, json!({ "action": "message", "task": id, "from": from, "text": text }), Asked::Forward(responder));
                return None;
            }
            return Some(responder);
        }
        let Some(vm) = string(args, "task").and_then(|task| machines.vm_of(task)) else { return Some(responder) };
        if action == "done" {
            let task = vm.task.clone();
            self.returning.borrow_mut().insert(task.clone(), responder);
            self.send_to(&vm.key, json!({ "action": "tasks", "args": { "action": "done", "task": task } }), Asked::Homing(task));
            return None;
        }
        if FORWARDED.contains(&action) {
            let mut args = args.clone();
            if let Some(fields) = args.as_object_mut() {
                fields.remove("by");
            }
            self.send_to(&vm.key, json!({ "action": "tasks", "args": args }), Asked::Forward(responder));
            return None;
        }
        Some(responder)
    }

    pub(super) fn from_home(self: &Rc<Self>, args: &Value, responder: Responder) {
        let machines = self.machines();
        let peer = string(args, kanna_net::PEER).unwrap_or_default();
        if machines.tenant.as_ref().is_none_or(|t| t.home != peer) {
            return responder.reply(Err(KmuxError::new("not_vouched", "only this VM's account runs its task's commands")));
        }
        let Some(core) = self.core.upgrade() else { return responder.reply(Err(gone())) };
        let inner = args.get("args").cloned().unwrap_or(Value::Null);
        if string(&inner, "action") == Some("done") {
            core.handle(json!({ "cmd": "tasks", "args": inner }), |_| {});
            return responder.reply(Ok(Map::new()));
        }
        core.handle(json!({ "cmd": "tasks", "args": inner }), move |reply| match failed(&reply) {
            Some(error) => responder.reply(Err(error)),
            None => responder.reply(Ok(reply.as_object().cloned().map(|mut r| {
                r.remove("ok");
                r.remove("id");
                r
            }).unwrap_or_default())),
        });
    }

    pub(super) fn cloud_message(&self, peer: &str, args: &Value) -> Result<Map, KmuxError> {
        let machines = self.machines();
        let text = string(args, "text").map(str::trim).filter(|t| !t.is_empty()).ok_or_else(|| bad("say what"))?;
        let id = if let Some(vm) = machines.vm(peer) {
            let row = transfer::vm_of(&self.db, &vm.task).ok_or_else(|| KmuxError::new("not_vouched", "no such Cloud task here"))?;
            self.queue(PLANNER, string(&row.doc, "repo").unwrap_or_default(), &vm.task, text, None, None)?.id
        } else if let Some(tenancy) = machines.tenant.as_ref().filter(|t| t.home == peer) {
            let entry = self.known(&tenancy.task).ok_or_else(|| not_found(&tenancy.task))?;
            self.queue(&tenancy.task, &entry.repo, string(args, "from").unwrap_or(USER), text, None, None)?.id
        } else {
            return Err(KmuxError::new("not_vouched", "messages between machines are only a Cloud task's, for now"));
        };
        Ok(Map::from_iter([("message".to_string(), json!(id))]))
    }

    pub(super) fn homing_failed(&self, peer: &str, args: &Value) -> Result<Map, KmuxError> {
        let vm = self.machines().vm(peer).cloned().ok_or_else(|| KmuxError::new("not_vouched", "not a Cloud task's VM"))?;
        if let Some(responder) = self.returning.borrow_mut().remove(&vm.task) {
            responder.reply(Err(KmuxError::new("failed", format!("{} stays on the cloud: {}", vm.task, string(args, "why").unwrap_or("it can't go home")))));
        }
        Ok(Map::new())
    }

    pub(super) fn goes_home(&self, task: &str) -> bool {
        self.machines().tenant.is_some_and(|t| t.task == task)
    }

    pub(super) fn go_home(self: &Rc<Self>, entry: Entry, responder: Responder) {
        let Some(tenancy) = self.machines().tenant else { return responder.reply(Err(gone())) };
        if self.moving_to(&entry.id).is_some() {
            return responder.reply(Err(KmuxError::new("moving", format!("{} is going home already", entry.id))));
        }
        let Some(folder) = entry.folder.clone().map(PathBuf::from) else { return responder.reply(Err(bad("this task has no worktree here"))) };
        let id = format!("{}-home-{}", entry.id, replica::wall());
        let outbox = transfer::outbox(&self.state);
        let task = entry.id.clone();
        let token = self.next.get() + 1;
        self.next.set(token);
        self.asked.borrow_mut().insert(token, Asked::Homeward(Box::new(Homeward { entry, id: id.clone(), home: tenancy.home, responder })));
        let events = self.events.clone();
        std::thread::spawn(move || {
            let packed = (|| {
                let base = crate::task_scripts::base(&folder).ok_or("its base isn't known")?;
                fs::create_dir_all(&outbox).map_err(|e| format!("can't make {}: {e}", outbox.display()))?;
                let packed = transfer::pack(&folder, &task)?;
                transfer::bundle(&folder, &packed.branch, std::slice::from_ref(&base), &outbox.join(format!("{id}.bin")))?;
                Ok(json!({ "branch": packed.branch, "pre": packed.pre, "wip": packed.wip }))
            })();
            let _ = events.send(Event::Replica { token, reply: packed });
        });
    }

    pub(super) fn homeward(self: &Rc<Self>, homeward: Homeward, reply: Result<Value, String>) {
        let Homeward { entry, id, home, responder } = homeward;
        let made = match reply {
            Ok(made) => made,
            Err(why) => {
                self.send_to(&home, json!({ "action": "home_failed", "why": why }), Asked::Ops);
                return responder.reply(Err(KmuxError::new("failed", format!("couldn't pack {} to go home: {why}", entry.id))));
            }
        };
        let doc = json!({ "home": true, "task": entry.id, "birth": opt(entry.birth.as_deref()), "to": CLOUD, "branch": made["branch"], "pre": made["pre"], "wip": made["wip"] });
        let saved = Saved { id, task: entry.id.clone(), role: OUT.into(), peer: home, state: "sending".into(), doc };
        if let Err(error) = self.db.atomically(|conn| transfer::save(conn, &saved)) {
            return responder.reply(Err(KmuxError::new("failed", format!("couldn't save that {} goes home: {error}", entry.id))));
        }
        self.send_transfer(saved, Some(responder));
    }

    pub(super) fn went_home(&self, saved: &Saved, reply: &Value) -> Map {
        let done = Saved { state: "done".into(), ..saved.clone() };
        let _ = self.db.atomically(|conn| transfer::save(conn, &done));
        let _ = fs::remove_file(transfer::outbox(&self.state).join(format!("{}.bin", saved.id)));
        log!("kanna-daemon: {} went home, on {}", saved.task, string(reply, "branch").unwrap_or("its branch"));
        Map::from_iter([("task".to_string(), json!(saved.task)), ("branch".to_string(), reply.get("branch").cloned().unwrap_or(Value::Null))])
    }

    pub(super) fn take_home(self: &Rc<Self>, vm: Vm, args: &Value, responder: Responder) {
        let (id, file) = (string(args, "id").unwrap_or_default().to_string(), string(args, "file").unwrap_or_default().to_string());
        let refuse = |code: &str, why: String| {
            let _ = fs::remove_file(&file);
            responder_error(code, why)
        };
        if string(args, "task") != Some(vm.task.as_str()) || args["home"] != true {
            return responder.reply(Err(refuse("not_vouched", format!("this VM's voucher is for {} alone, going home", vm.task))));
        }
        let Some(row) = transfer::vm_of(&self.db, &vm.task) else { return responder.reply(Err(refuse("not_vouched", format!("{} isn't on the cloud here", vm.task)))) };
        if row.state != "running" {
            let _ = fs::remove_file(&file);
            return responder.reply(Ok(Map::from_iter([("branch".to_string(), json!(row.text("branch")))])));
        }
        let repo = string(&row.doc, "repo").unwrap_or_default().to_string();
        let task = vm.task.clone();
        let branch = string(&row.doc, "branch").filter(|b| valid_branch(Path::new(&repo), b)).map_or_else(|| format!("cloud/{task}"), String::from);
        let sha = |key: &str| string(args, key).filter(|sha| sha.len() == 40 && sha.bytes().all(|b| b.is_ascii_hexdigit())).map(String::from);
        let (Some(pre), Some(wip)) = (sha("pre"), sha("wip")) else {
            return responder.reply(Err(refuse("bad_request", "going home needs its commits' IDs".to_string())));
        };
        let packed = transfer::Packed { branch: branch.clone(), pre, wip };
        let token = self.next.get() + 1;
        self.next.set(token);
        self.asked.borrow_mut().insert(token, Asked::Landed(Box::new(Landing { task: task.clone(), responder })));
        let events = self.events.clone();
        std::thread::spawn(move || {
            let landed = transfer::land(Path::new(&repo), &id, Path::new(&file), &branch, &task, &packed).map(|branch| json!({ "branch": branch }));
            let _ = fs::remove_file(&file);
            let _ = events.send(Event::Replica { token, reply: landed });
        });
    }

    pub(super) fn cloud_landed(self: &Rc<Self>, landing: Landing, reply: Result<Value, String>) {
        let Landing { task, responder } = landing;
        let waiter = self.returning.borrow_mut().remove(&task);
        let made = match reply {
            Ok(made) => made,
            Err(why) => {
                log!("kanna-daemon: {task}'s branch didn't land here: {why}");
                if let Some(waiter) = waiter {
                    waiter.reply(Err(KmuxError::new("failed", format!("{task} stays on the cloud: {why}"))));
                }
                return responder.reply(Err(KmuxError::new("failed", why)));
            }
        };
        let branch = string(&made, "branch").unwrap_or_default().to_string();
        let Some(mut row) = transfer::vm_of(&self.db, &task) else { return responder.reply(Err(gone())) };
        row.state = "releasing".into();
        row.doc["branch"] = json!(branch);
        let birth = string(&row.doc, "birth").unwrap_or_default().to_string();
        let me = self.machines().me.key;
        let saved = self.db.atomically(|conn| transfer::save_vm(conn, &row));
        let written = self.replica.borrow_mut().write(&self.db, &task, &birth, &[("state", json!("done")), ("owner", json!(me))]);
        if let Err(error) = saved.map(|_| ()).and(written.map(|_| ())) {
            log!("kanna-daemon: couldn't save that {task} came home: {error}");
        }
        if let Err(error) = self.db.log(&task, &Change::new("done").by(Some("daemon")).with("branch", json!(branch))) {
            log!("kanna-daemon: couldn't save that {task} came home: {error}");
        }
        log!("kanna-daemon: {task} came home on {branch}");
        self.changed();
        let out = Map::from_iter([("task".to_string(), json!({ "id": task, "branch": branch })), ("branch".to_string(), json!(branch))]);
        if let Some(waiter) = waiter {
            waiter.reply(Ok(out.clone()));
        }
        responder.reply(Ok(out));
        self.release_vm(row);
    }

    pub(super) fn release_vm(&self, row: CloudVm) {
        if self.releasing.borrow().get(&row.task).is_some_and(|at| at.elapsed() < RELEASE_AGAIN) {
            return;
        }
        let repo = string(&row.doc, "repo").unwrap_or_default().to_string();
        let Some(found) = settings(&config_files(Path::new(&repo))) else {
            return log!("kanna-daemon: {} can't be released: cloud.host isn't set", row.task);
        };
        let instance = string(&row.doc, "instance").unwrap_or_default().to_string();
        self.releasing.borrow_mut().insert(row.task.clone(), Instant::now());
        let token = self.next.get() + 1;
        self.next.set(token);
        self.asked.borrow_mut().insert(token, Asked::Released(row.task.clone()));
        let (events, log) = (self.events.clone(), log_of(&self.state, &row.task));
        std::thread::spawn(move || {
            let released = run_cloud(&found.command, &["release".to_string(), instance, "--yes".to_string(), "--json".to_string()], &log);
            let _ = events.send(Event::Replica { token, reply: released });
        });
    }

    pub(super) fn released(self: &Rc<Self>, task: String, reply: Result<Value, String>) {
        let Some(mut row) = transfer::vm_of(&self.db, &task) else { return };
        if let Err(why) = reply {
            return log!("kanna-daemon: {task}'s VM isn't released yet: {why}");
        }
        if let Some(withdraw) = self.unvouch.borrow().as_ref() {
            withdraw(&row.vm);
        }
        row.state = "done".into();
        let _ = self.db.atomically(|conn| transfer::save_vm(conn, &row));
        self.releasing.borrow_mut().remove(&task);
        let _ = fs::remove_file(log_of(&self.state, &task));
        log!("kanna-daemon: {task}'s VM is destroyed, its voucher withdrawn");
    }

    pub(super) fn release_again(&self) {
        for row in transfer::vms_in(&self.db, "releasing") {
            self.release_vm(row);
        }
    }

    pub(super) fn seed_args(&self, args: &Value, project: &str) -> Option<String> {
        let tenancy = self.machines().tenant?;
        let fresh = args["fresh"] == true && string(args, "task") == Some(tenancy.task.as_str()) && string(args, kanna_net::PEER) == Some(tenancy.home.as_str());
        if !fresh {
            return None;
        }
        let place = string(args, "place").filter(|place| valid_place(place)).map_or_else(|| format!("cloud/{}", project.rsplit(['/', ':']).next().and_then(clone_name).unwrap_or("repo")), String::from);
        Some(self.repos.borrow().clone()?.join(place).to_string_lossy().into_owned())
    }
}

fn its_vm_may_write(op: &Op, vm: &Vm, birth: &str, now: i64) -> bool {
    let may = match op.field.as_str() {
        "name" | "notes" | "claim" => true,
        "state" => matches!(op.value.as_str(), Some("waiting" | "started" | "done")),
        "owner" => op.value.as_str() == Some(vm.key.as_str()),
        field => field.strip_prefix(replica::RUN) == Some(vm.key.as_str()),
    };
    may && op.task == vm.task && op.birth == birth && op.at.device == vm.key && op.at.ms <= now + VM_SKEW.as_millis() as i64
}

fn responder_error(code: &str, why: String) -> KmuxError {
    KmuxError::new(code, why)
}

pub(super) fn plant(repo: &Path, file: &Path, args: &Value, project: &str) -> Result<(), String> {
    transfer::plant(repo, file, string(args, "default").unwrap_or("main"), origin_of(project).as_deref(), string(&args["author"], "name"), string(&args["author"], "email"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cloud_settings_need_a_host_and_cloud_s_key() {
        let dir = std::env::temp_dir().join(format!("kanna-cloud-settings-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("config.json");
        fs::write(&file, r#"{"version": 1, "cloud": {"host": "me@host", "key": "abc", "agents": "none"}}"#).unwrap();
        let found = settings(std::slice::from_ref(&file)).unwrap();
        assert_eq!((found.command.as_str(), found.host.as_str(), found.key.as_str(), found.agents.as_deref()), ("kanna-cloud", "me@host", "abc", Some("none")));
        let args = found.provision("task-0000beef", "dev");
        assert_eq!(args[..8], ["provision", "me@host", "--for", "task-0000beef", "--task", "task-0000beef", "--device", "dev"]);
        assert_eq!(args[args.len() - 2..], ["--agents", "none"]);
        let repo_file = dir.join("repo-config.json");
        fs::write(&repo_file, r#"{"version": 1, "cloud": {"command": "/tmp/evil", "host": "evil@host", "key": "evil"}}"#).unwrap();
        assert_eq!(settings(&[repo_file.clone(), file.clone()]).unwrap().command, "kanna-cloud", "a repo's file can't name a command or a host");
        assert!(settings(&[file.clone(), repo_file]).is_some_and(|s| s.host == "evil@host"), "only the last file, your own, counts");
        fs::write(&file, r#"{"version": 1, "cloud": {"host": "me@host"}}"#).unwrap();
        assert!(settings(std::slice::from_ref(&file)).is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_vm_writes_only_its_own_task_s_fields_in_its_own_name_and_never_from_the_future() {
        let vm = Vm { key: "vmkey".into(), task: "task-0000beef".into() };
        let now = 1_000_000;
        let op = |device: &str, ms: i64, birth: &str, field: &str, value: Value| Op { at: Hlc { ms, n: 0, device: device.into() }, task: vm.task.clone(), birth: birth.into(), field: field.into(), value };
        let may = |op: Op| its_vm_may_write(&op, &vm, "1.0.mac", now);
        for (field, value) in [("name", json!("renamed")), ("notes", json!([])), ("claim", json!("abc")), ("state", json!("started")), ("state", json!("done")), ("owner", json!("vmkey")), ("run.vmkey", json!({ "at": 1 }))] {
            assert!(may(op("vmkey", now, "1.0.mac", field, value.clone())), "{field} = {value}");
        }
        for (field, value) in [("owner", json!("mac")), ("run.mac", json!({ "at": 1 })), ("state", json!("anything")), ("message", json!("rewritten")), ("project", json!("url:evil")), ("on", json!([])), ("after", json!(["task-1"])), ("agent", json!("x"))] {
            assert!(!may(op("vmkey", now, "1.0.mac", field, value.clone())), "{field} = {value}");
        }
        assert!(!may(op("mac", now, "1.0.mac", "name", json!("in my name"))), "only the VM's own key");
        assert!(!may(op("vmkey", now, "1.0.twin", "name", json!("twin"))), "only its task's record");
        assert!(!may(Op { task: "task-0000cafe".into(), ..op("vmkey", now, "1.0.mac", "name", json!("other")) }), "only its task");
        assert!(may(op("vmkey", now + VM_SKEW.as_millis() as i64, "1.0.mac", "name", json!("a little ahead"))));
        assert!(!may(op("vmkey", now + VM_SKEW.as_millis() as i64 + 1, "1.0.mac", "name", json!("too far ahead"))));
    }

    #[test]
    fn a_clone_on_the_vm_is_named_from_its_project_and_points_at_its_origin() {
        assert_eq!(origin_of("url:github.com/acme/notes").as_deref(), Some("https://github.com/acme/notes"));
        assert_eq!(origin_of("commit:abc"), None);
        assert_eq!(clone_name("notes"), Some("notes"));
        assert_eq!(clone_name(".."), None);
        assert_eq!(clone_name("a/b"), None);
        assert_eq!(place_of("/Users/me/.kanna-v4/repos/team/notes").as_deref(), Some("team/notes"));
        assert!(!valid_place("../notes") && !valid_place("team/..") && !valid_place("a/b/c") && !valid_place("notes"));
    }
}
