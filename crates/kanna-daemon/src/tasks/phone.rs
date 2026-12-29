use super::*;
use crate::agents::home;
use crate::messages::{KANNA as FROM_KANNA, PHONE};
use kanna_detect::last_words::{self, Words};
use std::io::{Read, Seek, SeekFrom};

const DONE_LATELY: usize = 5;

const WORDS_AGAIN: [Duration; 2] = [Duration::ZERO, Duration::from_secs(2)];

pub const PROJECT: &str = "project:";

const PROJECT_BIRTH: &str = "project";

const CLONE: &str = "clone:";

const RAN: &str = "ran:";

const LISTS: [&str; 3] = ["desk", "shelf", "merging"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProjectRecord {
    pub repo: String,
    pub name: String,
    pub planner: Option<String>,
    pub clones: Vec<String>,
    pub ran: Vec<String>,
}

impl ProjectRecord {
    pub fn planner_machine(&self, me: &str, live: &dyn Fn(&str) -> bool) -> Option<String> {
        let clones: Vec<&str> = self.clones.iter().map(String::as_str).filter(|k| live(k)).collect();
        let ran: Vec<&str> = self.ran.iter().map(String::as_str).filter(|k| clones.contains(k)).collect();
        let chosen = self.planner.as_deref().filter(|k| live(k)).or_else(|| ran.iter().copied().find(|k| *k == me)).or_else(|| ran.first().copied()).or_else(|| clones.iter().copied().find(|k| *k == me)).or_else(|| clones.first().copied());
        chosen.map(String::from)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub id: Option<String>,
    pub from: String,
    pub at: f64,
    pub text: String,
}

impl Note {
    pub fn values(notes: &[Note]) -> Value {
        Value::Array(notes.iter().map(|n| json!({ "id": n.id, "from": n.from, "at": num(n.at), "text": n.text })).collect())
    }

    pub fn list(value: Option<&Value>) -> Vec<Note> {
        value.and_then(Value::as_array).into_iter().flatten().filter_map(|n| Some(Note { id: string(n, "id").map(String::from), from: string(n, "from")?.to_string(), at: n.get("at").and_then(Value::as_f64).unwrap_or(0.0), text: string(n, "text")?.to_string() })).collect()
    }
}

pub(crate) fn tail(file: &Path) -> Option<String> {
    let mut file = fs::File::open(file).ok()?;
    let size = file.metadata().ok()?.len();
    let from = size.saturating_sub(last_words::READ);
    file.seek(SeekFrom::Start(from)).ok()?;
    let mut bytes = vec![];
    file.read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    Some(match from {
        0 => text,
        _ => text.split_once('\n').map_or(String::new(), |(_, rest)| rest.to_string()),
    })
}

fn newest_in(dir: &Path, wanted: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).filter(|p| wanted(p)).max_by_key(|p| fs::metadata(p).and_then(|m| m.modified()).ok())
}

fn claude_transcript(folder: &Path, session: Option<&str>) -> Option<PathBuf> {
    let config = std::env::var_os("CLAUDE_CONFIG_DIR").filter(|d| !d.is_empty()).map_or_else(|| home().join(".claude"), PathBuf::from);
    let real = fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
    let slug: String = real.to_string_lossy().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let dir = config.join("projects").join(slug);
    let named = session.map(|id| dir.join(format!("{id}.jsonl"))).filter(|p| p.is_file());
    named.or_else(|| newest_in(&dir, |p| p.extension().is_some_and(|e| e == "jsonl")))
}

fn codex_rollout(session: &str) -> Option<PathBuf> {
    let codex = std::env::var_os("CODEX_HOME").filter(|d| !d.is_empty()).map_or_else(|| home().join(".codex"), PathBuf::from);
    let mut days = vec![codex.join("sessions")];
    for _ in 0..3 {
        days = days.iter().flat_map(|dir| fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path())).collect();
    }
    days.iter().find_map(|day| newest_in(day, |p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("rollout-") && n.ends_with(&format!("{session}.jsonl")))))
}

fn opencode_words(session: &str) -> Option<Words> {
    let data = std::env::var_os("XDG_DATA_HOME").filter(|d| !d.is_empty()).map_or_else(|| home().join(".local/share"), PathBuf::from);
    let db = data.join("opencode/opencode.db");
    if !db.is_file() || !session.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        return None;
    }
    let query = format!("select p.data as data from part p join message m on m.id = p.message_id where p.session_id = '{session}' and json_extract(m.data, '$.role') = 'assistant' and json_extract(p.data, '$.type') = 'text' order by p.id desc limit 1");
    let out = Command::new("/usr/bin/sqlite3").arg("-readonly").arg("-json").arg(&db).arg(query).output().ok().filter(|o| o.status.success())?;
    let rows = serde_json::from_slice::<Value>(&out.stdout).ok()?;
    let part: Value = serde_json::from_str(rows.as_array()?.first()?.get("data")?.as_str()?).ok()?;
    let text = part["text"].as_str()?.trim();
    (!text.is_empty()).then(|| Words { text: text.to_string(), asking: false })
}

fn read_words(entry: &Entry) -> Option<Words> {
    match program(&entry.agent).rsplit('/').next().unwrap_or_default() {
        "claude" => last_words::claude(&tail(&claude_transcript(Path::new(entry.folder.as_deref()?), entry.session.as_deref())?)?),
        "codex" => {
            let found = entry.session.clone().or_else(|| codex_session(Path::new(entry.folder.as_deref()?)))?;
            last_words::codex(&tail(&codex_rollout(&found)?)?)
        }
        "opencode" => {
            let found = entry.session.clone().or_else(|| opencode_session(Path::new(entry.folder.as_deref()?)))?;
            opencode_words(&found)
        }
        _ => None,
    }
}

fn claude_session_file(pid: i32) -> Option<PathBuf> {
    let config = crate::messages::claude_config(pid);
    let entry: Value = serde_json::from_str(&fs::read_to_string(config.join("sessions").join(format!("{pid}.json"))).ok()?).ok()?;
    let job = crate::messages::parked_job(&config, pid).and_then(Result::ok);
    let session = job.and_then(|j| j.session).or_else(|| string(&entry, "sessionId").map(String::from))?;
    let cwd = PathBuf::from(string(&entry, "cwd")?);
    let real = fs::canonicalize(&cwd).unwrap_or(cwd);
    let slug: String = real.to_string_lossy().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    Some(config.join("projects").join(slug).join(format!("{session}.jsonl"))).filter(|p| p.is_file())
}

impl Tasks {
    pub fn stopped_asking(&self, pane: &str, task: &str) -> bool {
        self.ending(pane) || self.known(task).is_some_and(|e| e.stopped.as_deref() == Some(Status::NeedsYou.as_str()))
    }

    pub fn answered_while_stopped(self: &Rc<Self>, task: &str) {
        if self.known(task).is_none_or(|e| e.asked.is_none()) {
            return;
        }
        log!("kanna-daemon: {task} was answered from the phone while it was stopped, so it starts again with the answers");
        self.alter(task, Change::new("answered").by(Some("phone")).with("how", json!("answered")), |e| e.asked = None);
        self.changed();
        self.refill();
    }

    pub fn session_file(&self, pane: &str, agent: &str, pid: i32, cwd: Option<&Path>) -> Option<PathBuf> {
        match agent {
            "claude" => claude_session_file(pid),
            "codex" => {
                let planned = self.db.planners().ok().into_iter().flatten().find(|(_, doc)| string(doc, "pane") == Some(pane)).and_then(|(_, doc)| string(&doc, "session").map(String::from));
                let session = self.pane_entry(pane).and_then(|e| e.session).or(planned).or_else(|| cwd.and_then(codex_session))?;
                codex_rollout(&session)
            }
            _ => None,
        }
    }

    pub fn revision(&self) -> u64 {
        self.revision.get()
    }

    pub(crate) fn revised(&self) {
        self.revision.set(self.revision.get() + 1);
    }

    fn me(&self) -> String {
        self.machines().me.name
    }

    pub(super) fn saw_status(&self, pane: &str, status: Option<Status>) {
        let Some(status) = status.map(|s| s.as_str().to_string()) else { return };
        let mut statuses = self.statuses.borrow_mut();
        if statuses.get(pane).is_none_or(|(old, _)| *old != status) {
            statuses.insert(pane.to_string(), (status, now()));
            self.revised();
        }
    }

    pub(super) fn keep_last_words(self: &Rc<Self>, pane: &str) {
        let wanted = self.running.borrow().iter().find(|r| r.pane == pane).map(|r| r.entry.clone());
        let Some(entry) = wanted.or_else(|| self.entries.borrow().iter().find(|e| e.held.as_deref() == Some(pane)).cloned()) else { return };
        if !self.spoke.borrow_mut().remove(&entry.id) {
            self.read_last_words(entry);
        }
    }

    pub fn spoke(&self, id: &str) {
        self.spoke.borrow_mut().insert(id.to_string());
        self.revised();
    }

    fn asks_the_phone(&self, id: &str) -> bool {
        let Ok(Some(asked)) = self.db.phone_asked(id) else { return false };
        !self.db.messages(Some(id)).unwrap_or_default().iter().any(|m| m.sender == PHONE && m.recipient == id && m.at > asked)
    }

    fn read_last_words(self: &Rc<Self>, entry: Entry) {
        let this = Rc::downgrade(self);
        crate::runtime::spawn("a task's last words", async move {
            let id = entry.id.clone();
            for pause in WORDS_AGAIN {
                tokio::time::sleep(pause).await;
                let reading = entry.clone();
                let read = crate::runtime::off_loop(move || read_words(&reading)).await.flatten();
                let Some(this) = this.upgrade() else { return };
                match read {
                    Some(words) => match this.db.put_said(&id, &words.text, words.asking) {
                        Ok(()) => this.revised(),
                        Err(error) => log!("kanna-daemon: couldn't keep {id}'s last words in {}: {error}", db::FILE),
                    },
                    None if pause == WORDS_AGAIN[1] => log!("kanna-daemon: found no last words for {id} in its agent's session"),
                    None => {}
                }
            }
        });
    }

    pub(super) fn sent_already(&self, client: &str) -> Option<Map> {
        if let Ok(Some(message)) = self.db.message_of(client) {
            let to = json!({ "id": message.recipient, "short": self.short(&message.recipient) });
            return Some(Map::from_iter([("message".to_string(), json!(message.id)), ("to".to_string(), to), ("state".to_string(), json!("sent")), ("warning".to_string(), Value::Null)]));
        }
        let noted = self.entries.borrow().iter().find(|e| e.notes.iter().any(|n| n.id.as_deref() == Some(client))).map(|e| e.id.clone())?;
        Some(Map::from_iter([("message".to_string(), Value::Null), ("to".to_string(), json!({ "id": noted, "short": self.short(&noted) })), ("state".to_string(), json!("waiting")), ("warning".to_string(), Value::Null)]))
    }

    pub(super) fn unstarted(&self, id: &str) -> bool {
        let starting = self.pending.borrow().values().any(|p| p.entry.id == id) || self.launching.borrow().contains(id);
        !starting && self.entries.borrow().iter().any(|e| e.id == id && e.folder.is_none() && e.held.is_none())
    }

    pub(super) fn note_for(&self, id: &str, from: &str, text: &str, client: Option<&str>) -> Result<Map, KmuxError> {
        let Some(mut entry) = self.entries.borrow().iter().find(|e| e.id == id).cloned() else { return Err(not_found(id)) };
        entry.notes.push(Note { id: client.map(String::from), from: from.to_string(), at: now(), text: text.to_string() });
        self.store(&entry, Place::Shelf, None, None)?;
        if let Some(found) = self.entries.borrow_mut().iter_mut().find(|e| e.id == id) {
            *found = entry;
        }
        self.changed();
        log!("kanna-daemon: a message from {from} goes with {id}'s first message");
        Ok(Map::from_iter([("message".to_string(), Value::Null), ("to".to_string(), json!({ "id": id, "short": self.short(id) })), ("state".to_string(), json!("waiting")), ("warning".to_string(), Value::Null)]))
    }

    pub(super) fn notes_listed(&self, entry: &Entry, named: &dyn Fn(&str) -> Value) -> Vec<Value> {
        let read = (entry.folder.is_some() || entry.held.is_some()).then_some(entry.made_at);
        entry.notes.iter().map(|n| json!({ "id": Value::Null, "at": num(n.at), "from": named(&n.from), "to": named(&entry.id), "repo": entry.repo, "delivered": read.map(|_| num(n.at)), "warning": Value::Null, "text": n.text })).collect()
    }

    fn last_event(&self, entry: &Entry) -> f64 {
        self.db.events(&entry.id).ok().and_then(|events| events.last().map(|e| e.at)).unwrap_or(entry.made_at)
    }

    pub fn fill_last_words(self: &Rc<Self>, task: &str) {
        if !self.db.said(task).is_ok_and(|said| said.is_empty()) || !self.db.phone_items(task, 0).is_ok_and(|items| items.is_empty()) {
            return;
        }
        let Some(entry) = self.open_tasks().into_iter().find(|e| e.id == task && e.folder.is_some()) else { return };
        self.read_last_words(entry);
    }

    fn queue_of(&self, entry: &Entry) -> Option<Value> {
        entry.queued.as_ref()?;
        Some(Self::queue_spot(&self.queue_info(entry)))
    }

    fn queue_spot(q: &Value) -> Value {
        let needs = q["needs"].as_str().filter(|_| q["state"] == "testing");
        let stage = match q["state"].as_str() {
            Some("testing") if needs.is_some() => "needs you",
            Some("testing") => q["label"].as_str().or(q["stage"].as_str()).unwrap_or("testing"),
            Some("landing") => "landing",
            _ => "queued",
        };
        let why = needs.or_else(|| q["why"].as_str().filter(|_| q["state"] == "landing"));
        json!({ "stage": stage, "position": q["position"], "after": q["afterName"].as_str().or(q["after"].as_str()), "why": why, "since": q["since"] })
    }

    fn status_of(&self, entry: &Entry, pane: Option<&str>) -> (String, f64) {
        if let Some(queue) = self.queue_of(entry) {
            return ("merging".into(), queue["since"].as_f64().unwrap_or_else(|| self.last_event(entry)));
        }
        let core = self.core.upgrade();
        let live = pane.zip(core.as_ref()).filter(|(pane, core)| alive(core, pane)).map(|(pane, _)| pane);
        if let Some(pane) = live {
            let seen = self.statuses.borrow().get(pane).cloned();
            let status = core.as_ref().and_then(|core| core.pane(pane)).and_then(|p| p.status().map(String::from));
            let since = seen.map_or_else(|| self.last_event(entry), |(_, at)| at);
            return match status.as_deref() {
                Some("needs-you") => ("needs".into(), since),
                Some("working") => ("working".into(), since),
                _ => match self.merge_label(entry) {
                    Some(label @ ("stale" | "ready" | "conflicts")) => (label.into(), since),
                    _ => ("idle".into(), since),
                },
            };
        }
        let last = self.last_event(entry);
        let status = if entry.folder.is_none() && entry.held.is_none() {
            if self.waits(entry).is_empty() { "waiting" } else { "blocked" }
        } else if entry.merge_failed.is_some() {
            "failed"
        } else if let Some(label @ ("stale" | "ready" | "conflicts")) = self.merge_label(entry) {
            label
        } else if entry.stopped.as_deref() == Some(Status::NeedsYou.as_str()) {
            "needs"
        } else {
            "stopped"
        };
        (status.to_string(), last)
    }

    fn after_of(&self, entry: &Entry) -> Vec<Value> {
        let waits = self.waits(entry);
        let ids: Vec<&String> = if !waits.is_empty() { waits.iter().collect() } else if !entry.stale.is_empty() { entry.stale.iter().collect() } else { entry.bases.iter().map(|b| &b.id).collect() };
        let replica = self.replica.borrow();
        let name = |id: &str| self.known(id).and_then(|e| e.name).or_else(|| replica.births(id).first().and_then(|r| r.text("name").map(String::from)));
        ids.into_iter().map(|id| json!({ "id": id, "name": opt(name(id).as_deref()) })).collect()
    }

    fn phone_status(&self, entry: &Entry, pane: Option<&str>) -> (String, f64) {
        let (status, since) = self.status_of(entry, pane);
        let status = if !["working", "needs", "waiting", "blocked", "merging"].contains(&status.as_str()) && self.asks_the_phone(&entry.id) { "needs".to_string() } else { status };
        (status, since)
    }

    fn item(&self, entry: &Entry, pane: Option<&str>) -> Value {
        let (status, since) = self.phone_status(entry, pane);
        json!({
            "id": entry.id,
            "name": entry.name.clone().unwrap_or_else(|| self.short(&entry.id)),
            "status": status,
            "since": num(since),
            "desk": self.on_desk(entry),
            "machine": self.me(),
            "agent": program(&entry.agent).rsplit('/').next().unwrap_or_default(),
            "branch": opt(entry.folder.as_deref().and_then(branch_of).as_deref()),
            "after": self.after_of(entry),
            "madeAt": num(entry.made_at),
            "queue": self.queue_of(entry).unwrap_or(Value::Null),
            "failed": entry.merge_failed.as_ref().map_or(Value::Null, |f| Self::failed_why(&json!(f))),
        })
    }

    pub fn shelf_here(&self, project: &str) -> Vec<Value> {
        let here = |repo: &str| identity(repo).as_deref() == Some(project);
        let mut tasks: Vec<Value> = vec![];
        for r in self.running.borrow().iter().filter(|r| here(&r.entry.repo)) {
            tasks.push(self.item(&r.entry, Some(&r.pane)));
        }
        for e in self.entries.borrow().iter().filter(|e| here(&e.repo)) {
            tasks.push(self.item(e, e.held.as_deref()));
        }
        tasks
    }

    pub fn busy_here(&self) -> Map {
        let mut busy: std::collections::BTreeMap<String, (u64, u64)> = Default::default();
        let mut count = |repo: &str, status: String| {
            let slot = match status.as_str() {
                "working" => 0,
                "needs" => 1,
                _ => return,
            };
            let Some(project) = identity(repo) else { return };
            let counts = busy.entry(project).or_default();
            if slot == 0 { counts.0 += 1 } else { counts.1 += 1 }
        };
        for r in self.running.borrow().iter() {
            count(&r.entry.repo, self.phone_status(&r.entry, Some(&r.pane)).0);
        }
        for e in self.entries.borrow().iter() {
            count(&e.repo, self.phone_status(e, e.held.as_deref()).0);
        }
        busy.into_iter().map(|(project, (working, needs))| (project, json!({ "working": working, "needs": needs }))).collect()
    }

    fn failed_why(failed: &Value) -> Value {
        match failed {
            Value::Object(f) => f.get("why").cloned().unwrap_or_else(|| json!("the queue didn't say why")),
            _ => Value::Null,
        }
    }

    fn last_known(&self, list: &str, row: &Value) -> Value {
        let id = string(row, "id").unwrap_or_default();
        let live = &row["live"];
        let (unstarted, agent, after) = {
            let replica = self.replica.borrow();
            let births = replica.births(id);
            let record = births.iter().find(|r| r.text("state").is_some_and(|s| s != "done"));
            (record.is_some_and(|r| r.text("state") == Some("waiting")), record.and_then(|r| r.text("agent")).unwrap_or(DEFAULT_AGENT).to_string(), record.map(|r| r.list("after")).unwrap_or_default())
        };
        let named = |id: &String| {
            let record = self.replica.borrow().births(id).first().and_then(|r| r.text("name").map(String::from));
            json!({ "id": id, "name": opt(record.as_deref()) })
        };
        let unheard: Vec<Value> = if live.is_null() && unstarted { after.iter().filter(|id| self.open_anywhere(id)).map(named).collect() } else { vec![] };
        let waits = ["waits", "stale", "bases"].iter().filter_map(|key| live[*key].as_array()).find(|list| !list.is_empty());
        let status = match string(row, "state").unwrap_or("stopped") {
            _ if list == "merging" => "merging",
            "merge-failed" => "failed",
            "needs-you" => "needs",
            known @ ("working" | "blocked" | "ready" | "stale" | "conflicts") => known,
            _ if !unheard.is_empty() => "blocked",
            _ if unstarted => "waiting",
            _ if live["running"] == true => "idle",
            _ => "stopped",
        };
        json!({
            "id": id,
            "name": string(row, "name").unwrap_or(id),
            "status": status,
            "since": row["born"],
            "agent": program(string(live, "agent").unwrap_or(&agent)).rsplit('/').next().unwrap_or_default(),
            "branch": live["branch"],
            "after": waits.cloned().unwrap_or(unheard),
            "madeAt": row["born"],
            "queue": if live["queue"].is_object() { Self::queue_spot(&live["queue"]) } else { Value::Null },
            "failed": Self::failed_why(&live["mergeFailed"]),
        })
    }

    fn placed_row(&self, list: &str, row: &Value, live: Option<Value>) -> Value {
        let mut item = live.unwrap_or_else(|| self.last_known(list, row));
        item["desk"] = json!(list == "desk");
        for field in ["machine", "awaySince", "starts", "why"] {
            item[field] = row[field].clone();
        }
        item
    }

    pub fn one_desk(&self, repo: &str, live: Vec<Value>) -> (Vec<Value>, Value) {
        let mut live: HashMap<(String, String), Value> = live.into_iter().filter_map(|item| Some(((string(&item, "machine")?.to_string(), string(&item, "id")?.to_string()), item))).collect();
        let mut tasks = vec![];
        let projects = self.projects(Some(repo));
        for project in &projects {
            for list in LISTS {
                for row in project[list].as_array().into_iter().flatten() {
                    let heard = string(row, "machine").zip(string(row, "id")).and_then(|(machine, id)| live.remove(&(machine.to_string(), id.to_string())));
                    tasks.push(self.placed_row(list, row, heard));
                }
            }
        }
        (tasks, projects.first().map_or(Value::Null, |p| p["limit"].clone()))
    }

    pub fn placed_item(&self, item: &mut Value) {
        let id = string(item, "id").unwrap_or_default().to_string();
        for project in self.projects(None) {
            for list in LISTS {
                if let Some(row) = project[list].as_array().into_iter().flatten().find(|row| row["id"] == id.as_str()) {
                    *item = self.placed_row(list, row, Some(item.take()));
                    return;
                }
            }
        }
    }

    pub fn project_records(&self) -> Vec<ProjectRecord> {
        let replica = self.replica.borrow();
        replica
            .records()
            .filter_map(|r| {
                let repo = r.task.strip_prefix(PROJECT)?.to_string();
                let strings = |keys: Vec<&str>| keys.into_iter().map(String::from).collect();
                Some(ProjectRecord { repo, name: r.text("name").unwrap_or_default().to_string(), planner: r.text("planner").map(String::from), clones: strings(r.keys_after(CLONE)), ran: strings(r.keys_after(RAN)) })
            })
            .collect()
    }

    pub fn project_record(&self, repo: &str) -> Option<ProjectRecord> {
        self.project_records().into_iter().find(|r| r.repo == repo)
    }

    pub(super) fn write_project(&self, repo: &str, fields: &[(&str, Value)]) {
        let task = format!("{PROJECT}{repo}");
        match self.replica.borrow_mut().write(&self.db, &task, PROJECT_BIRTH, fields) {
            Ok(0) => return,
            Ok(_) => {}
            Err(error) => return log!("kanna-daemon: couldn't keep project {repo} in {}: {error}", db::FILE),
        }
        self.revised();
        self.sync_at.set(Instant::now());
    }

    pub fn publish_projects(&self, mine: &[(String, String, bool)]) {
        let me = self.machines().me.key;
        if me.is_empty() {
            return;
        }
        let (clone, ran) = (format!("{CLONE}{me}"), format!("{RAN}{me}"));
        for (repo, name, planned) in mine {
            let mut fields = vec![(clone.as_str(), json!(true)), ("name", json!(name))];
            if *planned {
                fields.push((ran.as_str(), json!(true)));
            }
            self.write_project(repo, &fields);
        }
        for gone in self.project_records().into_iter().filter(|r| r.clones.contains(&me) && !mine.iter().any(|(repo, _, _)| *repo == r.repo)) {
            self.write_project(&gone.repo, &[(clone.as_str(), Value::Null)]);
        }
    }

    pub fn set_planner(&self, repo: &str, key: &str) {
        self.write_project(repo, &[("planner", json!(key))]);
    }

    fn done_rows(&self, project: &str) -> Vec<(String, bool)> {
        let done = self.db.done_tasks().unwrap_or_default();
        let queue = self.db.queued(false).unwrap_or_default();
        let landed = |id: &str| queue.iter().rev().find(|q| q.task == id).is_some_and(|q| q.state == "landed");
        done.iter().filter(|(row, _)| identity(&row.repo).as_deref() == Some(project)).take(DONE_LATELY).map(|(row, _)| (Entry::from_row(row).name.unwrap_or_else(|| row.id.clone()), landed(&row.id))).collect()
    }

    pub fn done_lately(&self, project: &str) -> (Vec<Value>, Vec<Value>) {
        let rows = self.done_rows(project);
        (rows.iter().map(|(name, _)| json!(name)).collect(), rows.iter().filter(|(_, landed)| *landed).map(|(name, _)| json!(name)).collect())
    }

    pub fn owner_of(&self, task: &str) -> Option<Option<String>> {
        if self.resolve(task).ok().flatten().is_some_and(|id| self.is_open(&id)) {
            return Some(None);
        }
        let machines = self.machines();
        let replica = self.replica.borrow();
        let record = replica.births(task).into_iter().find(|r| r.text("state").is_some_and(|s| s != "done"))?;
        Some(Some(machines.name_of(record.text("owner")?)))
    }

    pub fn task_here(&self, task: &str) -> Result<Map, KmuxError> {
        let id = self.resolve(task)?.ok_or_else(|| not_found(task))?;
        let running = self.running.borrow().iter().find(|r| r.entry.id == id).map(|r| (r.entry.clone(), Some(r.pane.clone())));
        let found = running.or_else(|| self.entries.borrow().iter().find(|e| e.id == id).map(|e| (e.clone(), e.held.clone())));
        let (entry, pane) = found.ok_or_else(|| not_found(task))?;
        let mut item = self.item(&entry, pane.as_deref());
        item["message"] = opt(entry.message.as_deref());
        let you = |sender: &str| sender == USER || sender == PHONE;
        let from = |sender: &str| match sender {
            sender if you(sender) => "you".to_string(),
            PLANNER | FROM_KANNA => sender.to_string(),
            sender if sender == id => entry.name.clone().unwrap_or_else(|| self.short(&id)),
            sender if db::is_task_id(sender) => self.known(sender).and_then(|e| e.name).unwrap_or_else(|| self.short(sender)),
            sender => sender.to_string(),
        };
        let started = entry.folder.is_some() || entry.held.is_some();
        let notes = entry.notes.iter().map(|n| json!({ "at": num(n.at), "from": from(&n.from), "you": you(&n.from), "text": n.text, "read": started.then(|| num(n.at)), "client": n.id }));
        let told = self.db.messages(Some(&id)).unwrap_or_default();
        let asking = crate::questions::waits(&self.db, &id);
        let mut thread: Vec<Value> = notes.chain(told.iter().map(|m| json!({ "at": num(m.at), "from": from(&m.sender), "you": you(&m.sender), "text": m.text, "read": m.delivered.map(num), "waits": (asking && m.delivered.is_none() && m.recipient == id).then_some("question") }))).collect();
        thread.sort_by(|a, b| a["at"].as_f64().partial_cmp(&b["at"].as_f64()).unwrap_or(std::cmp::Ordering::Equal));
        let said: Vec<Value> = self.db.said(&id).unwrap_or_default().iter().map(|w| json!({ "at": num(w.at), "asking": w.asking, "text": w.text })).collect();
        let items: Vec<Value> = self.db.phone_items(&id, 0).unwrap_or_default().iter().map(|i| json!({ "seq": i.seq, "at": num(i.at), "kind": i.kind, "doc": i.doc })).collect();
        Ok(Map::from_iter([("task".to_string(), item), ("thread".to_string(), Value::Array(thread)), ("said".to_string(), Value::Array(said)), ("items".to_string(), Value::Array(items))]))
    }

    pub fn task_record(&self, task: &str) -> Option<Map> {
        let message = {
            let replica = self.replica.borrow();
            let record = replica.births(task).into_iter().find(|r| r.text("state").is_some_and(|s| s != "done"))?;
            record.text("message").map(String::from)
        };
        let (list, row) = self.projects(None).into_iter().find_map(|project| LISTS.into_iter().find_map(|list| project[list].as_array()?.iter().find(|row| row["id"] == task).map(|row| (list, row.clone()))))?;
        let mut item = self.placed_row(list, &row, None);
        item["message"] = opt(message.as_deref());
        Some(Map::from_iter([("task".to_string(), item), ("thread".to_string(), json!([])), ("said".to_string(), json!([])), ("items".to_string(), json!([]))]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_go_with_the_first_message_and_it_stays_as_written() {
        let entry = Entry { message: Some("Do the thing".into()), notes: vec![Note { id: None, from: "user".into(), at: 1.0, text: "Don't forget X".into() }, Note { id: None, from: "task-1".into(), at: 2.0, text: "And Y".into() }], ..Default::default() };
        assert_eq!(entry.brief().as_deref(), Some("Do the thing\n\n[message from user] Don't forget X\n\n[message from task-1] And Y"));
        assert_eq!(entry.message.as_deref(), Some("Do the thing"));
        assert_eq!(Note::list(Some(&Note::values(&entry.notes))), entry.notes);
    }

    #[test]
    fn a_claude_transcript_is_found_by_its_folder_and_session() {
        let dir = std::env::temp_dir().join(format!("kanna-words-{}", std::process::id()));
        let config = dir.join("config");
        let folder = dir.join("a.b/work");
        fs::create_dir_all(&folder).unwrap();
        let real = fs::canonicalize(&folder).unwrap();
        let slug: String = real.to_string_lossy().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
        let projects = config.join("projects").join(slug);
        fs::create_dir_all(&projects).unwrap();
        fs::write(projects.join("one.jsonl"), "{}").unwrap();
        std::env::set_var("CLAUDE_CONFIG_DIR", &config);
        assert_eq!(claude_transcript(&folder, Some("one")), Some(projects.join("one.jsonl")));
        assert_eq!(claude_transcript(&folder, Some("gone")), Some(projects.join("one.jsonl")), "a resumed session may have a new ID");
        std::env::remove_var("CLAUDE_CONFIG_DIR");
        fs::remove_dir_all(&dir).unwrap();
    }
}
