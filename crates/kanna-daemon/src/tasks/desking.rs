use super::*;
use crate::desk;
use crate::replica::{Peer, Record, Roster};
use std::borrow::Cow;

const QUEUE: &str = "queue";
const CHECKED_BEFORE: &str = "commit:";
const LOOK_EVERY: Duration = Duration::from_secs(10);
const SURVEY_EVERY: Duration = Duration::from_secs(3);
const LIVE: &str = "live:";
const GONE: &str = "gone:";
const FACTS: [&str; 14] = ["agent", "branch", "waits", "bases", "stale", "conflict", "mergeFailed", "merge", "mainConflicts", "asked", "script", "holding", "stopped", "queue"];

#[derive(Default)]
pub(super) struct Live {
    epoch: Cell<i64>,
    rev: Cell<u64>,
    looked: Cell<Option<(Instant, u64)>>,
    republished: Cell<Option<Instant>>,
    told: Cell<u64>,
    mine: RefCell<HashMap<String, (u64, Value)>>,
    theirs: RefCell<HashMap<String, Heard>>,
    merged: RefCell<HashSet<String>>,
    gone: RefCell<HashMap<String, f64>>,
    roster: RefCell<Roster>,
    pub(super) retell: Cell<bool>,
}

#[derive(Clone, Default)]
struct Heard {
    at: f64,
    epoch: i64,
    rev: u64,
    tasks: Map,
}

impl Heard {
    fn read(value: &Value) -> Heard {
        Heard { at: value["at"].as_f64().unwrap_or(0.0), epoch: value["epoch"].as_i64().unwrap_or(0), rev: value["rev"].as_u64().unwrap_or(0), tasks: value["tasks"].as_object().cloned().unwrap_or_default() }
    }

    fn to_value(&self) -> Value {
        json!({ "at": self.at, "epoch": self.epoch, "rev": self.rev, "tasks": self.tasks })
    }
}

struct Target {
    id: String,
    birth: String,
    owner: String,
    here: Option<Entry>,
    record: Option<Record>,
}

impl Target {
    fn project(&self, tasks: &Tasks) -> Option<String> {
        match &self.here {
            Some(entry) => tasks.desk_key(&entry.repo),
            None => self.record.as_ref().and_then(desk::key),
        }
    }
}

fn why_not(code: &str, message: String) -> KmuxError {
    KmuxError::new(code, message)
}

impl Tasks {
    pub(super) fn on_desk(&self, entry: &Entry) -> bool {
        if entry.queued.is_some() {
            return false;
        }
        let said = {
            let replica = self.replica.borrow();
            entry.birth.as_deref().and_then(|birth| replica.record(&entry.id, birth)).filter(|r| desk::placed(r)).map(desk::picked)
        };
        said.unwrap_or_else(|| self.running.borrow().iter().any(|r| r.entry.id == entry.id))
    }

    pub(super) fn rests_on_desk(&self, entry: &Entry) -> bool {
        let replica = self.replica.borrow();
        let Some(record) = entry.birth.as_deref().and_then(|birth| replica.record(&entry.id, birth)) else { return false };
        entry.queued.is_none() && desk::picked(record) && !Self::owes(entry, record)
    }

    fn owes(entry: &Entry, record: &Record) -> bool {
        let acted = entry.acted.as_deref().and_then(Hlc::parse);
        desk::asked(record).is_some_and(|stamp| acted.is_none_or(|acted| *stamp > acted))
    }

    pub(super) fn alone(&self, repo: &str) -> Option<String> {
        let Some(project) = identity(repo) else { return Some(repo.to_string()) };
        if !project.starts_with(CHECKED_BEFORE) {
            return None;
        }
        let clones: HashSet<PathBuf> = self.clones().into_iter().filter(|other| identity(other).as_deref() == Some(project.as_str())).map(|other| crate::projects::canonical(Path::new(&other))).collect();
        (clones.len() > 1).then(|| repo.to_string())
    }

    pub(super) fn desk_key(&self, repo: &str) -> Option<String> {
        match self.alone(repo) {
            Some(clone) => Some(desk::alone(self.replica.borrow().me(), &clone)),
            None => identity(repo),
        }
    }

    pub(super) fn republish(&self, now: Instant) {
        if self.live.republished.get().is_some_and(|at| now.duration_since(at) < LOOK_EVERY) || self.replica.borrow().me().is_empty() {
            return;
        }
        self.live.republished.set(Some(now));
        let mut held: Vec<(Entry, Place, Option<String>)> = self.entries.borrow().iter().map(|e| (e.clone(), Place::Shelf, e.held.clone())).collect();
        held.extend(self.running.borrow().iter().map(|r| (r.entry.clone(), r.place, Some(r.pane.clone()))));
        let mut alone: HashMap<String, Option<String>> = HashMap::new();
        for (entry, place, pane) in held {
            let clone = alone.entry(entry.repo.clone()).or_insert_with(|| self.alone(&entry.repo)).clone();
            let differs = {
                let replica = self.replica.borrow();
                entry.birth.as_deref().and_then(|birth| replica.record(&entry.id, birth)).is_some_and(|r| r.text("clone") != clone.as_deref() || r.text("project") != identity(&entry.repo).as_deref())
            };
            if differs {
                let _ = self.store(&entry, place, pane.as_deref(), None);
            }
        }
    }

    pub(super) fn write_desk(&self, changes: &[(&str, &str, bool)], who: &str) -> Result<Vec<String>, KmuxError> {
        let by = self.made_by(who);
        let mut replica = self.replica.borrow_mut();
        let ops: Vec<Op> = changes.iter().map(|(task, birth, on)| replica.restate(task, birth, "desk", json!({ "on": on, "by": by }))).collect();
        self.db.atomically(|conn| replica.commit(conn, &ops)).map_err(|error| KmuxError::new("failed", format!("couldn't save the Desk in {}: {error}", db::FILE)))?;
        replica.applied(&ops);
        drop(replica);
        self.sync_at.set(Instant::now());
        self.revised();
        self.live.retell.set(true);
        Ok(ops.iter().map(|op| op.at.text()).collect())
    }

    pub(super) fn off_the_desk(&self, id: &str, by: Option<&str>, always: bool) -> Option<String> {
        let birth = self.known(id)?.birth?;
        let picked = {
            let replica = self.replica.borrow();
            if replica.me().is_empty() {
                return None;
            }
            replica.record(id, &birth).is_some_and(desk::picked)
        };
        if !picked && !always {
            return None;
        }
        self.write_desk(&[(id, &birth, false)], by.unwrap_or(USER)).map_err(|error| log!("kanna-daemon: {}", error.message)).ok()?.pop()
    }

    fn was_open(&self, reference: &str) -> Option<String> {
        let replica = self.replica.borrow();
        let known = !replica.births(reference).is_empty();
        known.then(|| reference.to_string())
    }

    fn target(&self, reference: &str) -> Result<Target, KmuxError> {
        let id = match self.task_of(reference) {
            Some(id) => id,
            None => self.resolve(reference)?.or_else(|| self.was_open(reference)).ok_or_else(|| KmuxError::new("not_found", format!("no task \"{reference}\"")))?,
        };
        let here = self.open_tasks().into_iter().find(|e| e.id == id);
        let replica = self.replica.borrow();
        let open: Vec<&Record> = replica.births(&id).into_iter().filter(|r| r.text("state").is_some_and(|s| s != "done")).collect();
        if let Some(entry) = here {
            let birth = entry.birth.clone().unwrap_or_default();
            let record = replica.record(&id, &birth).cloned();
            return Ok(Target { owner: replica.me().to_string(), record, birth, here: Some(entry), id });
        }
        if open.len() > 1 {
            drop(replica);
            return Err(why_not("ambiguous", format!("two machines made a task {}: make one again with kanna task new", self.short(&id))));
        }
        let Some(record) = open.first().cloned().cloned() else {
            drop(replica);
            return Err(why_not("done", format!("{} is done", self.short(&id))));
        };
        drop(replica);
        let owner = record.text("owner").unwrap_or_default().to_string();
        let machines = self.machines();
        if !machines.peers.iter().any(|p| p.key == owner) {
            return Err(why_not("not_found", format!("{} is on {}, which isn't one of your machines any more", self.short(&id), machines.name_of(&owner))));
        }
        Ok(Target { birth: record.birth.clone(), owner, here: None, record: Some(record), id })
    }

    fn pickable(&self, target: &Target) -> Result<(), KmuxError> {
        let short = self.short(&target.id);
        if self.ambiguous(&target.id) {
            return Err(why_not("ambiguous", format!("{short} can't start: another machine made a task with its ID at the same time; make it again with kanna task new")));
        }
        if let Some(entry) = &target.here {
            self.startable(entry)?;
            let me = self.machines().me.name;
            if entry.folder.is_none() && entry.held.is_none() && entry.birth.is_some() && !allowed(&entry.on, &me) {
                return Err(why_not("not_here", format!("{short} runs on {}, not {me}", entry.on.join(", "))));
            }
            return Ok(());
        }
        let Some(record) = &target.record else { return Ok(()) };
        let name = self.machines().name_of(&target.owner);
        if let Some(queued) = record.text("queued") {
            return Err(why_not("queued", format!("{short} is in the merge queue ({queued}): `kanna task merge --cancel {short}` takes it out")));
        }
        let facts = self.heard(&target.owner).tasks.get(&target.id).cloned().unwrap_or(Value::Null);
        if let Some(to) = string(&facts, "moving") {
            return Err(why_not("moving", format!("{short} is moving to {to}: it carries on there")));
        }
        if record.text("state") != Some("waiting") {
            return Ok(());
        }
        if !allowed(&record.list("on"), &name) {
            return Err(why_not("not_here", format!("{short} runs on {}, not {name}", record.list("on").join(", "))));
        }
        let waits: Vec<String> = match facts["waits"].as_array() {
            Some(waits) => waits.iter().filter_map(|w| string(w, "id")).map(String::from).collect(),
            None => record.list("after").into_iter().filter(|id| self.open_anywhere(id)).collect(),
        };
        if !waits.is_empty() {
            let them = if waits.len() > 1 { "they're" } else { "it's" };
            return Err(why_not("blocked", format!("{short} waits for {}: it can start once {them} ready or done", waits.iter().map(|id| self.label(id)).collect::<Vec<_>>().join(", "))));
        }
        match string(&facts, "conflict") {
            Some(why) => Err(why_not("blocked", format!("{short} stays blocked: {why}; it tries again when one of them is ready at a new head"))),
            None => Ok(()),
        }
    }

    fn has_room(&self, target: &Target, freed: Option<&str>) -> Result<(), KmuxError> {
        let Some(key) = target.project(self) else { return Ok(()) };
        let project = self.seen().into_iter().find(|p| p["project"] == key.as_str());
        let Some(project) = project else { return Ok(()) };
        let kept = project["desk"].as_array().into_iter().flatten().filter(|row| row["id"] != target.id.as_str() && row["id"].as_str() != freed).count();
        if kept < TASKS_PER_PROJECT {
            return Ok(());
        }
        let place = target.here.as_ref().map(|e| e.repo.clone()).or_else(|| string(&project, "name").map(String::from)).unwrap_or(key);
        let over = match kept + 1 - TASKS_PER_PROJECT {
            1 => "one".to_string(),
            more => more.to_string(),
        };
        Err(why_not("task_limit", format!("{place} has {kept} tasks on the Desk: move {over} to the Shelf with `kanna task shelve TASK` first")))
    }

    fn picked_already(&self, target: &Target) -> bool {
        match (&target.here, &target.record) {
            (Some(entry), _) => self.on_desk(entry),
            (None, Some(record)) => desk::on_desk(record),
            _ => false,
        }
    }

    fn shared(&self, target: &Target) -> bool {
        !target.birth.is_empty() && target.record.is_some() && !self.replica.borrow().me().is_empty()
    }

    fn away_reply(&self, target: &Target, starts: bool) -> Map {
        Map::from_iter([
            ("task".to_string(), json!(target.id)),
            ("machine".to_string(), json!(self.machines().name_of(&target.owner))),
            ("starts".to_string(), json!(starts)),
            ("away".to_string(), json!(self.is_offline(&target.owner))),
        ])
    }

    pub(super) fn pick(self: &Rc<Self>, args: &Value, responder: Responder) {
        match self.picking_of(args) {
            Err(error) => responder.reply(Err(error)),
            Ok((target, room)) => self.pick_it(target, room, who(args).unwrap_or(USER), responder),
        }
    }

    fn picking_of(&self, args: &Value) -> Result<(Target, Option<Target>), KmuxError> {
        let reference = string(args, "task").ok_or_else(|| bad("say which task"))?;
        let target = self.target(reference)?;
        let room = string(args, "room").map(|room| self.target(room)).transpose()?.filter(|room| room.id != target.id && self.picked_already(room));
        if !self.picked_already(&target) {
            self.pickable(&target)?;
            self.has_room(&target, room.as_ref().map(|r| r.id.as_str()))?;
        }
        Ok((target, room))
    }

    fn pick_it(self: &Rc<Self>, target: Target, room: Option<Target>, who: &str, responder: Responder) {
        if self.picked_already(&target) {
            let Some(entry) = &target.here else {
                let starts = target.record.as_ref().is_some_and(|r| desk::unacted(r).is_some());
                let running = self.heard(&target.owner).tasks.get(&target.id).is_some_and(|facts| facts["running"] == true);
                if starts || running {
                    return responder.reply(Ok(self.away_reply(&target, starts)));
                }
                if let Err(error) = self.pickable(&target).and_then(|()| self.write_desk(&[(&target.id, &target.birth, true)], who)) {
                    return responder.reply(Err(error));
                }
                self.changed();
                return responder.reply(Ok(self.away_reply(&target, true)));
            };
            let pane = self.running.borrow().iter().find(|r| r.entry.id == target.id).map(|r| r.pane.clone());
            let live = |pane: &String| self.core.upgrade().is_some_and(|core| alive(&core, pane));
            if let Some(pane) = pane.as_ref().filter(|pane| live(pane)) {
                return responder.reply(Ok(self.with_machine(Self::reply_out(&target.id, pane, entry.folder.as_deref(), true), None)));
            }
            if pane.is_some() {
                let again: &[(&str, &str, bool)] = if self.shared(&target) { &[(&target.id, &target.birth, true)] } else { &[] };
                if let Err(error) = self.pickable(&target).and_then(|()| self.write_desk(again, who)) {
                    return responder.reply(Err(error));
                }
            }
            return self.act(&target.id, true, Answer::To(responder));
        }
        let mut changes: Vec<(&str, &str, bool)> = room.iter().filter(|r| self.shared(r)).map(|r| (r.id.as_str(), r.birth.as_str(), false)).collect();
        if self.shared(&target) {
            changes.push((&target.id, &target.birth, true));
        }
        if let Err(error) = self.write_desk(&changes, who) {
            return responder.reply(Err(error));
        }
        if let Some(room) = room.filter(|room| room.here.is_some()) {
            self.act(&room.id, false, Answer::Then(Box::new(|_| {})));
        }
        if target.here.is_some() {
            return self.act(&target.id, true, Answer::To(responder));
        }
        self.changed();
        responder.reply(Ok(self.away_reply(&target, true)));
    }

    pub(super) fn shelve(self: &Rc<Self>, args: &Value, responder: Responder) {
        let target = match string(args, "task").ok_or_else(|| bad("say which task")).and_then(|reference| self.target(reference)) {
            Ok(target) => target,
            Err(error) => return responder.reply(Err(error)),
        };
        let short = self.short(&target.id);
        if !self.picked_already(&target) {
            let queued = target.here.as_ref().and_then(|e| e.queued.clone()).or_else(|| target.record.as_ref().and_then(|r| r.text("queued").map(String::from)));
            return responder.reply(Err(match queued {
                Some(queued) => why_not("queued", format!("{short} is in the merge queue ({queued}): `kanna task merge --cancel {short}` takes it out")),
                None => why_not("on_shelf", format!("{short} is on the Shelf: `kanna task pick {short}` moves it to the Desk")),
            }));
        }
        let who = who(args).unwrap_or(USER);
        if self.shared(&target) {
            if let Err(error) = self.write_desk(&[(&target.id, &target.birth, false)], who) {
                return responder.reply(Err(error));
            }
        }
        if target.here.is_some() {
            return self.act(&target.id, false, Answer::To(responder));
        }
        self.changed();
        let mut reply = self.away_reply(&target, false);
        let running = self.heard(&target.owner).tasks.get(&target.id).is_some_and(|facts| facts["running"] == true);
        reply.insert("running".into(), json!(running));
        responder.reply(Ok(reply));
    }

    fn with_machine(&self, mut out: Map, why: Option<&str>) -> Map {
        out.insert("machine".into(), json!(self.machines().me.name));
        out.insert("starts".into(), json!(false));
        if let Some(why) = why {
            out.insert("why".into(), json!(why));
        }
        out
    }

    pub(super) fn follow_desk(self: &Rc<Self>) {
        if self.moving_instance.borrow().is_some() || self.replica.borrow().me().is_empty() {
            return;
        }
        let due: Vec<String> = {
            let replica = self.replica.borrow();
            let owes = |e: &Entry| e.birth.as_deref().and_then(|birth| replica.record(&e.id, birth)).is_some_and(|record| Self::owes(e, record));
            let due = |e: &Entry| owes(e) && !self.is_starting(&e.id) && !self.acting.borrow().contains_key(&e.id) && self.moving_to(&e.id).is_none();
            let mut ids: Vec<String> = self.entries.borrow().iter().filter(|e| due(e)).map(|e| e.id.clone()).collect();
            ids.extend(self.running.borrow().iter().filter(|r| due(&r.entry)).map(|r| r.entry.id.clone()));
            ids
        };
        for id in due {
            self.act(&id, false, Answer::Then(Box::new(|_| {})));
        }
    }

    fn act(self: &Rc<Self>, id: &str, unshared: bool, answer: Answer) {
        if self.is_starting(id) || self.acting.borrow().contains_key(id) {
            let task = id.to_string();
            return self.once_started.borrow_mut().entry(task.clone()).or_default().push(Box::new(move |this| this.act(&task, unshared, answer)));
        }
        let Some(entry) = self.open_tasks().into_iter().find(|e| e.id == id) else {
            return answer.reply(Err(why_not("done", format!("{id} is done"))));
        };
        let record = entry.birth.as_deref().and_then(|birth| self.replica.borrow().record(id, birth).cloned());
        let stamp = record.as_ref().and_then(|r| r.written("desk")).map(Hlc::text);
        let on = if stamp.is_some() { record.as_ref().is_some_and(desk::picked) } else { unshared };
        let by = record.as_ref().and_then(|r| {
            let by = &r.get("desk")["by"];
            let who = string(by, "who")?;
            let machine = string(by, "machine")?;
            Some(match machine == self.replica.borrow().me() || !who.starts_with("term-") {
                true => who.to_string(),
                false => format!("{who}@{}", self.machines().name_of(machine)),
            })
        });
        self.acting.borrow_mut().insert(id.to_string(), stamp.clone());
        let (this, task) = (Rc::downgrade(self), id.to_string());
        let done = move |result: Result<Map, KmuxError>| {
            if let Some(this) = this.upgrade() {
                this.acted(&task, stamp, on, result, answer);
            }
        };
        let pane = self.running.borrow().iter().find(|r| r.entry.id == id).map(|r| r.pane.clone());
        let live = pane.as_deref().zip(self.core.upgrade()).is_some_and(|(pane, core)| alive(&core, pane));
        if entry.queued.is_some() && pane.is_none() {
            return done(Ok(Map::new()));
        }
        match (on, pane) {
            (true, Some(pane)) if live => done(Ok(Self::reply_out(id, &pane, entry.folder.as_deref(), true))),
            (true, Some(pane)) => self.resumed(entry, move |this, entry| {
                let (id, folder) = (entry.id.clone(), entry.folder.clone());
                let again = Rc::downgrade(this);
                this.revive(&pane, Some(this.again(&entry)), move |result| {
                    if let (Ok(pane), Some(this)) = (&result, again.upgrade()) {
                        this.note(pane, Change::new("started").by(by.as_deref()));
                    }
                    done(result.map(|pane| Self::reply_out(&id, &pane, folder.as_deref(), true)))
                });
            }),
            (true, None) => {
                if let Err(error) = self.startable(&entry) {
                    return done(Err(error));
                }
                self.prepare(entry, true, by, Answer::Then(Box::new(done)));
            }
            (false, Some(pane)) => {
                let running = live;
                self.hold(pane.clone(), entry, Place::Desk, by, move |_, held| {
                    done(held.map(|entry| Map::from_iter([("task".to_string(), json!(entry.id)), ("pane".to_string(), json!(pane)), ("running".to_string(), json!(running))])));
                })
            }
            (false, None) => {
                let running = entry.held.as_deref().zip(self.core.upgrade()).is_some_and(|(pane, core)| alive(&core, pane));
                done(Ok(Map::from_iter([("task".to_string(), json!(id)), ("pane".to_string(), opt(entry.held.as_deref())), ("running".to_string(), json!(running))])))
            }
        }
    }

    fn acted(self: &Rc<Self>, id: &str, stamp: Option<String>, on: bool, result: Result<Map, KmuxError>, answer: Answer) {
        self.acting.borrow_mut().remove(id);
        let why = result.as_ref().err().map(|error| error.message.clone());
        if let Some(why) = why.as_deref().filter(|_| on) {
            log!("kanna-daemon: {id} is on the Desk, but it didn't start: {why}");
        }
        let kept = why.clone().filter(|_| on);
        let unsaved = self.known(id).is_some_and(|e| e.acted != stamp || e.why != kept);
        if unsaved {
            let change = kept.as_ref().map(|why| Change::new("didn't start").moved(Place::Shelf, Place::Desk).by(Some("daemon")).with("why", json!(why)));
            self.amend(id, change, |e| {
                e.acted = stamp.clone();
                e.why = kept.clone();
            });
        }
        self.settled(id);
        if unsaved || self.live.retell.get() {
            self.changed();
        } else if on {
            self.revised();
        }
        self.refill();
        let reply = match result {
            Ok(out) => Ok(self.with_machine(out, None)),
            Err(_) if on && stamp.is_some() => Ok(self.with_machine(Map::from_iter([("task".to_string(), json!(id))]), why.as_deref())),
            Err(error) => Err(error),
        };
        answer.reply(reply);
    }

    pub(super) fn acting_on(&self, id: &str) -> Option<Option<String>> {
        self.acting.borrow().get(id).cloned()
    }

    pub(super) fn take_picked(&self, now: Instant) {
        if self.moving_instance.borrow().is_some() {
            return;
        }
        let me = self.machines().me.name;
        let waiting: Vec<(String, String, String, String)> = {
            let replica = self.replica.borrow();
            let left = |r: &&Record| desk::on_desk(r) && r.text("state") == Some("waiting") && r.text("clone").is_none() && r.text("owner").is_some_and(|o| o != replica.me()) && replica.births(&r.task).len() == 1 && allowed(&r.list("on"), &me) && r.list("after").iter().all(|id| !replica.open_task(id));
            replica.records().filter(left).filter_map(|r| Some((r.task.clone(), r.birth.clone(), r.text("owner")?.to_string(), r.text("project")?.to_string()))).collect()
        };
        for (task, birth, owner, project) in waiting {
            if !self.away_long(&owner, now) || self.is_open(&task) || self.clone_of(&project).is_none_or(|repo| self.placed(&repo).is_err()) {
                continue;
            }
            log!("kanna-daemon: {task} was picked, and its owner {} has been away {}s, so it runs here", self.machines().name_of(&owner), takeover_after().as_secs());
            let taken = self.replica.borrow_mut().take(&self.db, &task, &birth, &owner);
            match taken {
                Ok(()) => {
                    self.sync_at.set(Instant::now());
                    self.adopt();
                }
                Err(error) => log!("kanna-daemon: couldn't take {task}: {error}"),
            }
        }
    }

    pub(super) fn placed_on_desk(&self) -> HashSet<String> {
        self.db.tasks().unwrap_or_default().into_iter().filter(|row| row.place == Place::Desk).map(|row| row.id).collect()
    }

    pub(super) fn follow_roster(&self, machines: &Roster) {
        if *self.live.roster.borrow() != *machines {
            *self.live.roster.borrow_mut() = machines.clone();
            self.revised();
            self.live.retell.set(true);
        }
    }

    pub(super) fn retell(&self) {
        let described = self.survey_due().then(|| self.described_shelf());
        if let Some(described) = &described {
            self.survey_from(described);
        }
        if self.live.retell.get() || self.live.told.get() != self.live.rev.get() {
            self.tell_app_with(|| described.map_or_else(|| self.view(), |described| self.view_of(described)));
        }
    }

    pub(super) fn tell_app(&self) {
        self.tell_app_with(|| self.view());
    }

    fn tell_app_with(&self, view: impl FnOnce() -> Value) {
        if let Some(on_change) = self.on_change.borrow().as_ref() {
            let view = view();
            self.live.retell.set(false);
            self.live.told.set(self.live.rev.get());
            on_change(view);
        }
    }

    pub fn projects_found(&self) {
        self.live.republished.set(None);
        self.sync_at.set(Instant::now());
    }

    pub(super) fn upgrade_desk(&self, placed: &HashSet<String>) {
        for entry in self.open_tasks() {
            let Some(birth) = entry.birth.clone() else { continue };
            let unsaid = {
                let replica = self.replica.borrow();
                let Some(record) = replica.record(&entry.id, &birth) else { continue };
                !desk::placed(record) && entry.queued.is_none() && placed.contains(&entry.id)
            };
            if !unsaid {
                continue;
            }
            let Ok(stamps) = self.write_desk(&[(&entry.id, &birth, true)], desk::UPGRADE) else { continue };
            self.amend(&entry.id, None, |e| e.acted = stamps.first().cloned());
            log!("kanna-daemon: {} was on a Desk, so it's on the project's one Desk", entry.id);
        }
    }

    fn state_word(facts: &Value) -> String {
        let (running, status) = (facts["running"] == true, string(facts, "status"));
        let word = match (running, status) {
            _ if facts["queue"].is_object() => "merging",
            _ if string(facts, "script").is_some() => return string(facts, "script").unwrap_or_default().to_string(),
            (false, _) if facts["mergeFailed"].is_object() => "merge-failed",
            (true, Some("needs-you")) => "needs-you",
            (true, Some("working")) => "working",
            _ if facts["merged"] == true => "merged",
            _ if matches!(string(facts, "merge"), Some("stale" | "conflicts" | "untested" | "ready")) => string(facts, "merge").unwrap_or_default(),
            _ if facts["replied"] == true => "replied",
            (false, _) if facts["asked"].is_object() => "needs-you",
            (false, _) if facts["waits"].as_array().is_some_and(|w| !w.is_empty()) || facts["conflict"].is_string() => "blocked",
            (false, _) => "stopped",
            (true, Some(status)) if status != "exited" => status,
            _ => "running",
        };
        word.to_string()
    }

    fn facts(&self, entry: &Entry, pane: Option<&str>, replied: &HashSet<String>, moving: Option<&str>, described: Option<&Value>) -> Value {
        let described = described.map_or_else(|| Cow::Owned(self.described(&Entry { held: pane.map(String::from), ..entry.clone() })), Cow::Borrowed);
        let mut facts = Map::new();
        for key in FACTS {
            if let Some(value) = described.get(key).filter(|v| !v.is_null() && **v != json!([])) {
                facts.insert(key.to_string(), value.clone());
            }
        }
        let shown = pane.zip(self.core.upgrade()).and_then(|(pane, core)| core.pane(pane));
        let status = shown.as_ref().and_then(|p| p.status());
        let extra = [
            ("pane", opt(pane)),
            ("workspace", opt(entry.workspace.as_deref())),
            ("running", described["running"].clone()),
            ("status", opt(status)),
            ("idleSince", self.idle_since(&entry.id, status).map_or(Value::Null, num)),
            ("run", opt(self.run_stage(&entry.id).as_deref())),
            ("moving", opt(moving)),
            ("replied", if replied.contains(&entry.id) { json!(true) } else { Value::Null }),
            ("merged", if self.live.merged.borrow().contains(&entry.id) { json!(true) } else { Value::Null }),
        ];
        facts.extend(extra.into_iter().filter(|(_, v)| !v.is_null()).map(|(k, v)| (k.to_string(), v)));
        let mut facts = Value::Object(facts);
        facts["state"] = json!(Self::state_word(&facts));
        facts
    }

    pub(super) fn found_merged(&self, looked: &HashSet<String>, merged: &HashSet<String>) {
        let known: HashSet<String> = self.live.merged.borrow().iter().filter(|id| !looked.contains(*id)).chain(merged).cloned().collect();
        if *self.live.merged.borrow() != known {
            *self.live.merged.borrow_mut() = known;
            self.revised();
        }
    }

    fn survey_due(&self) -> bool {
        self.live.looked.get().is_none_or(|(at, seen)| seen != self.revision.get() || at.elapsed() >= SURVEY_EVERY)
    }

    fn survey(&self) {
        if self.survey_due() {
            self.survey_from(&[]);
        }
    }

    pub(super) fn survey_from(&self, described: &[Value]) {
        if self.live.epoch.get() == 0 {
            self.live.epoch.set(replica::wall());
        }
        let replied: HashSet<String> = self.waiting.borrow().iter().filter(|m| m.recipient == PLANNER).map(|m| m.sender.clone()).collect();
        let mut open: Vec<(Entry, Option<String>)> = self.entries.borrow().iter().map(|e| (e.clone(), e.held.clone())).collect();
        open.extend(self.running.borrow().iter().map(|r| (r.entry.clone(), Some(r.pane.clone()))));
        let described: HashMap<&str, &Value> = described.iter().filter_map(|task| Some((task["id"].as_str()?, task))).collect();
        let moving = self.moving_out();
        let now: Vec<(String, Value)> = open.iter().map(|(e, pane)| (e.id.clone(), self.facts(e, pane.as_deref(), &replied, moving.get(&e.id).map(String::as_str), described.get(e.id.as_str()).copied()))).collect();
        let mut mine = self.live.mine.borrow_mut();
        mine.retain(|id, _| now.iter().any(|(open, _)| open == id));
        let next = self.live.rev.get() + 1;
        for (id, facts) in now {
            if mine.get(&id).is_none_or(|(_, was)| *was != facts) {
                self.live.rev.set(next);
                mine.insert(id, (next, facts));
            }
        }
        self.live.looked.set(Some((Instant::now(), self.revision.get())));
    }

    pub(super) fn live_after(&self, seen: &Value) -> Option<Value> {
        self.survey();
        let (epoch, rev) = (self.live.epoch.get(), self.live.rev.get());
        let known = if seen["epoch"].as_i64() == Some(epoch) { seen["rev"].as_u64().unwrap_or(0) } else { 0 };
        if known == rev {
            return None;
        }
        let tasks: Map = self.live.mine.borrow().iter().filter(|(_, (at, _))| *at > known).map(|(id, (_, facts))| (id.clone(), facts.clone())).collect();
        Some(json!({ "epoch": epoch, "rev": rev, "tasks": tasks }))
    }

    pub(super) fn live_seen(&self, peer: &str) -> Value {
        let heard = self.heard(peer);
        json!({ "epoch": heard.epoch, "rev": heard.rev })
    }

    fn heard(&self, peer: &str) -> Heard {
        if let Some(heard) = self.live.theirs.borrow().get(peer) {
            return heard.clone();
        }
        let kept = self.db.meta(&format!("{LIVE}{peer}")).ok().flatten().and_then(|text| serde_json::from_str::<Value>(&text).ok());
        let heard = kept.map(|v| Heard::read(&v)).unwrap_or_default();
        self.live.theirs.borrow_mut().insert(peer.to_string(), heard.clone());
        heard
    }

    pub(super) fn keep_heard(&self, peer: &str) {
        let heard = self.heard(peer).to_value().to_string();
        if let Err(error) = self.db.put_meta(&format!("{LIVE}{peer}"), &heard) {
            log!("kanna-daemon: couldn't keep {}'s last known states in {}: {error}", self.machines().name_of(peer), db::FILE);
        }
    }

    pub(super) fn hear(&self, peer: &str, live: Option<&Value>) {
        let mut heard = self.heard(peer);
        let minute = |at: f64| (at / 60.0).floor();
        let due = minute(heard.at) != minute(now());
        heard.at = now();
        let news = live.filter(|l| l.is_object());
        if let Some(live) = news {
            let said = Heard::read(live);
            if said.epoch != heard.epoch {
                heard.tasks.clear();
            }
            let replica = self.replica.borrow();
            heard.tasks.extend(said.tasks);
            heard.tasks.retain(|id, _| replica.births(id).iter().all(|r| r.text("owner") == Some(peer) && r.text("state") != Some("done")));
            (heard.epoch, heard.rev) = (said.epoch, said.rev);
        }
        self.live.theirs.borrow_mut().insert(peer.to_string(), heard);
        if news.is_some() || due {
            self.keep_heard(peer);
        }
        if news.is_some() {
            self.revised();
            self.live.retell.set(true);
        }
    }

    fn since(&self, peer: &str) -> Option<Option<f64>> {
        let away = self.away.borrow().get(peer).map(|away| away.since.elapsed().as_secs_f64())?;
        let heard = self.heard(peer).at;
        Some(Some(if heard > 0.0 { heard } else { now() - away }))
    }

    fn removed_at(&self, owner: &str) -> f64 {
        if let Some(at) = self.live.gone.borrow().get(owner) {
            return *at;
        }
        let key = format!("{GONE}{owner}");
        let at = self.db.meta(&key).ok().flatten().and_then(|at| at.parse().ok()).unwrap_or_else(|| {
            let at = now();
            let _ = self.db.put_meta(&key, &at.to_string());
            at
        });
        self.live.gone.borrow_mut().insert(owner.to_string(), at);
        at
    }

    fn seen(&self) -> Vec<Value> {
        let machines = self.machines();
        let replica = self.replica.borrow();
        let me = Peer { key: replica.me().to_string(), name: machines.me.name.clone() };
        let away = |key: &str| match machines.peers.iter().any(|p| p.key == key) {
            true => self.since(key),
            false => Some(Some(self.removed_at(key))),
        };
        desk::view(&replica.records().collect::<Vec<_>>(), &machines.peers, &me, &away)
    }

    pub(super) fn projects(&self, only: Option<&str>) -> Vec<Value> {
        self.survey_from(&[]);
        self.projects_surveyed(only)
    }

    pub(super) fn projects_surveyed(&self, only: Option<&str>) -> Vec<Value> {
        let only = only.map(|repo| (repo.to_string(), self.desk_key(repo)));
        let mut projects = self.seen();
        if let Some((repo, Some(key))) = &only {
            projects.retain(|p| p["project"] == key.as_str());
            if projects.is_empty() {
                projects.push(json!({ "project": key, "folder": repo, "name": desk::name_of(repo), "limit": TASKS_PER_PROJECT, "count": 0, "desk": [], "shelf": [], "merging": [], "left": [] }));
            }
        }
        let me = self.replica.borrow().me().to_string();
        let clones: HashMap<String, String> = match &only {
            Some((repo, Some(key))) => HashMap::from([(key.clone(), repo.clone())]),
            _ => self.clones().into_iter().rev().filter_map(|repo| Some((identity(&repo)?, repo))).collect(),
        };
        let facts: HashMap<String, Value> = {
            let mut facts = HashMap::new();
            let replica = self.replica.borrow();
            for peer in self.machines().peers {
                let theirs = |id: &str| replica.births(id).iter().any(|r| r.text("owner") == Some(peer.key.as_str()));
                facts.extend(self.heard(&peer.key).tasks.into_iter().filter(|(id, _)| theirs(id)));
            }
            facts.extend(self.live.mine.borrow().iter().map(|(id, (_, f))| (id.clone(), f.clone())));
            facts
        };
        let own = format!("{}{me}:", desk::ALONE);
        for project in &mut projects {
            let key = string(project, "project").unwrap_or_default().to_string();
            let folder = clones.get(&key).cloned().or_else(|| key.strip_prefix(&own).map(String::from));
            project["folder"] = opt(folder.as_deref());
            if let Some(folder) = folder.as_deref().filter(|_| !key.starts_with("url:") && string(project, "name") == Some(&desk::name_of(&key))) {
                project["name"] = json!(desk::name_of(folder));
            }
            for list in ["desk", "shelf", "merging"] {
                for row in project[list].as_array_mut().into_iter().flatten() {
                    let id = string(row, "id").unwrap_or_default().to_string();
                    row["short"] = json!(self.short(&id));
                    let Some(facts) = facts.get(&id) else { continue };
                    for key in ["pane", "workspace", "state"] {
                        row[key] = facts.get(key).cloned().unwrap_or(Value::Null);
                    }
                    if facts["running"] == true {
                        row["why"] = Value::Null;
                    }
                    row["live"] = facts.clone();
                }
            }
        }
        projects
    }

    pub(super) fn merge_came_back(&self, id: &str) -> Option<String> {
        self.off_the_desk(id, Some(QUEUE), true)
    }
}
