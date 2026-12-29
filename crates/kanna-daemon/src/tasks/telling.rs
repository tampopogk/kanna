use super::*;
use crate::desk;
use crate::desk_news::{Burst, Item, Told};
use crate::planner_moves::{OUT, WAITING};
use crate::replica::Record;
use std::collections::{BTreeMap, BTreeSet};

pub(super) const TOLD: &str = "news:";
const MET: &str = "news.met";

#[derive(Default)]
pub(super) struct News {
    open: Cell<bool>,
    told: RefCell<HashMap<String, Told>>,
    met: RefCell<BTreeMap<String, Value>>,
    bursts: RefCell<HashMap<String, Burst>>,
    looked: Cell<Option<(Instant, u64)>>,
    planners: RefCell<Vec<String>>,
}

impl News {
    pub(super) fn forget(&self) {
        self.open.set(false);
        self.bursts.borrow_mut().clear();
        self.looked.set(None);
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Ear {
    Open,
    Held,
    Gone,
}

fn parsed(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or(Value::Null)
}

impl Tasks {
    fn open_news(&self) {
        if self.news.open.replace(true) {
            return;
        }
        let read = |prefix: &str| {
            self.db.metas(prefix).unwrap_or_else(|error| {
                log!("kanna-daemon: can't read what the planners were told in {}: {error}", db::FILE);
                vec![]
            })
        };
        *self.news.told.borrow_mut() = read(TOLD).into_iter().map(|(key, text)| (key[TOLD.len()..].to_string(), Told::read(&parsed(&text)))).collect();
        let met = read(MET).into_iter().next().map_or(Value::Null, |(_, text)| parsed(&text));
        *self.news.met.borrow_mut() = met.as_object().into_iter().flatten().map(|(peer, vector)| (peer.clone(), vector.clone())).collect();
    }

    pub(super) fn made_by(&self, who: &str) -> Value {
        let machines = self.machines();
        let elsewhere = who.split_once('@').and_then(|(pane, name)| Some((pane, machines.peers.iter().find(|p| p.name == name)?.key.clone())));
        let (who, machine) = elsewhere.unwrap_or_else(|| (who, self.replica.borrow().me().to_string()));
        json!({ "machine": machine, "who": who })
    }

    pub(super) fn said_in_record(&self, entry: &Entry, change: &Change) -> Option<(&'static str, Value)> {
        let by = self.made_by(change.by.as_deref().unwrap_or(USER));
        let how = match change.what {
            "made" => return Some((desk_news::MADE, json!({ "by": by, "maker": self.maker(change.by.as_deref()) }))),
            "queued" | "unqueued" | "done" => change.what,
            "merge failed" => desk_news::FAILED,
            _ => return None,
        };
        let detail = match change.what {
            "done" => entry.queued.as_ref().and_then(|_| self.resolved_landing(&entry.id)).map(|merge| format!("its conflicts with main resolved by the queue{}", if merge.is_empty() { String::new() } else { format!(" in {}", &merge[..merge.len().min(8)]) })),
            "merge failed" => string(&change.doc, "why").map(String::from),
            _ => None,
        };
        Some((desk_news::CHANGE, json!({ "how": how, "by": by, "detail": detail })))
    }

    fn maker(&self, by: Option<&str>) -> Value {
        let Some(pane) = by else { return Value::Null };
        let cwd = self.core.upgrade().and_then(|core| core.pane(pane)).and_then(|p| p.cwd);
        let task = self.task_of(pane).or_else(|| cwd.as_deref().and_then(|cwd| self.task_in_folder(Path::new(cwd))).map(|e| e.id));
        if let Some(task) = task {
            return json!({ "task": task });
        }
        match project(cwd.as_deref()).filter(|_| self.planners().iter().any(|p| p == pane)) {
            Some(repo) => json!({ "planner": repo.file_name().map_or_else(|| repo.to_string_lossy(), |n| n.to_string_lossy()) }),
            None => Value::Null,
        }
    }

    fn maker_said(&self, made: &Value) -> String {
        match (string(&made["maker"], "task"), string(&made["maker"], "planner")) {
            (Some(task), _) => self.label(task),
            (_, Some(name)) => match string(&made["by"], "machine").filter(|machine| *machine != self.replica.borrow().me()) {
                Some(machine) => format!("the planner of {name} on {}", self.machines().name_of(machine)),
                None => format!("the planner of {name}"),
            },
            _ => "you".into(),
        }
    }

    pub fn merged(&self, task: &str, merge: Merge) {
        let mut replica = self.replica.borrow_mut();
        let ended = replica.births(task).into_iter().filter(|r| r.text("state") == Some("done") && r.text("owner") == Some(replica.me())).max_by_key(|r| r.born()).map(|r| r.birth.clone());
        let Some(birth) = ended else { return };
        if let Err(error) = replica.write(&self.db, task, &birth, &[(desk_news::MERGED, merge.to_value())]) {
            return log!("kanna-daemon: couldn't save whether {task} is merged in {}: {error}", db::FILE);
        }
        self.sync_at.set(Instant::now());
    }

    pub(super) fn met(&self, peer: &str, vector: &Value) {
        self.open_news();
        if self.news.met.borrow().contains_key(peer) {
            return;
        }
        self.news.met.borrow_mut().insert(peer.to_string(), vector.clone());
        let mut told = self.news.told.borrow_mut();
        let saved = self.db.atomically(|_| {
            self.save_met()?;
            told.iter_mut().try_for_each(|(repo, told)| {
                told.met(peer, vector);
                self.save_told(repo, told)
            })
        });
        if let Err(error) = saved {
            log!("kanna-daemon: couldn't save what {} had when it was met: {error}", self.machines().name_of(peer));
        }
    }

    pub(super) fn part_with_strangers(&self, machines: &Roster) {
        self.open_news();
        let before = self.news.met.borrow().len();
        self.news.met.borrow_mut().retain(|peer, _| machines.peers.iter().any(|p| p.key == *peer));
        if self.news.met.borrow().len() != before {
            if let Err(error) = self.save_met() {
                log!("kanna-daemon: couldn't save which machines are left: {error}");
            }
        }
    }

    fn save_met(&self) -> rusqlite::Result<()> {
        let met: Map = self.news.met.borrow().iter().map(|(peer, vector)| (peer.clone(), vector.clone())).collect();
        self.db.put_meta(MET, &Value::Object(met).to_string())
    }

    fn save_told(&self, repo: &str, told: &Told) -> rusqlite::Result<()> {
        self.db.put_meta(&format!("{TOLD}{repo}"), &told.to_value().to_string())
    }

    fn keep_told(&self, repo: &str, told: Told) {
        if self.news.told.borrow().get(repo) == Some(&told) {
            return;
        }
        if let Err(error) = self.save_told(repo, &told) {
            log!("kanna-daemon: couldn't save what {repo}'s planner knows of its Desk: {error}");
        }
        self.news.told.borrow_mut().insert(repo.to_string(), told);
    }

    fn drop_told(&self, repo: &str) {
        self.news.bursts.borrow_mut().remove(repo);
        if self.news.told.borrow_mut().remove(repo).is_some() {
            if let Err(error) = self.db.drop_meta(&format!("{TOLD}{repo}")) {
                log!("kanna-daemon: couldn't forget what {repo}'s planner knew of its Desk: {error}");
            }
        }
    }

    fn ear(&self, repo: &str, planners: &[String]) -> Ear {
        if self.move_of(repo).is_some_and(|m| !m.is(OUT, &[WAITING])) {
            return Ear::Held;
        }
        if self.gone_to(repo).is_some() {
            return Ear::Gone;
        }
        if self.planner_terminal(repo, planners).is_some() {
            return Ear::Open;
        }
        let kept = self.kept_planner(repo).filter(|kept| kept["running"] == true);
        let pane = kept.as_ref().and_then(|kept| string(kept, "pane"));
        match pane.zip(self.core.upgrade()).is_some_and(|(pane, core)| core.pane(pane).is_some()) {
            true => Ear::Held,
            false => Ear::Gone,
        }
    }

    fn desk_records(&self, repo: &str) -> Vec<Record> {
        let Some(key) = self.desk_key(repo) else { return vec![] };
        let machines = self.machines();
        let replica = self.replica.borrow();
        let ours = |r: &&Record| r.text("owner").is_some_and(|owner| owner == replica.me() || machines.peers.iter().any(|p| p.key == owner));
        replica.records().filter(|r| !r.task.starts_with(PROJECT) && r.text("state").is_some()).filter(ours).filter(|r| desk::key(r).as_ref() == Some(&key)).cloned().collect()
    }

    fn untold(&self, repo: &str, told: &mut Told) -> Vec<Item> {
        let me = self.replica.borrow().me().to_string();
        let planners = self.planners();
        let mine = |by: &Value| {
            let who = string(by, "who").unwrap_or_default();
            who == crate::desk::UPGRADE || by["machine"] == me.as_str() && planners.iter().any(|p| p == who) && self.planner_terminal(repo, &[who.to_string()]).is_some()
        };
        let mut items = vec![];
        for record in self.desk_records(repo) {
            for change in told.news(&record, mine) {
                let on = record.text("owner").filter(|owner| *owner != me).map(|owner| self.machines().name_of(owner));
                let item = Item::new(&record, &self.short(&record.task), on, &change);
                items.push(match change.what {
                    What::Made => item.made(&self.maker_said(record.get(desk_news::MADE)), record.list("after").iter().map(|id| self.label(id)).collect()),
                    _ => item,
                });
            }
        }
        items
    }

    fn settled_told(&self, repo: &str, mut told: Told) -> Told {
        told.settle(self.desk_records(repo).iter(), &self.replica.borrow().vector());
        told
    }

    fn first_told(&self, repo: &str) -> Told {
        let mut told = self.settled_told(repo, Told::default());
        self.news.met.borrow().iter().for_each(|(peer, vector)| told.met(peer, vector));
        told
    }

    pub(super) fn told_to_send(&self, repo: &str) -> Value {
        self.open_news();
        let Some(mut told) = self.news.told.borrow().get(repo).cloned() else { return self.first_told(repo).to_value() };
        self.untold(repo, &mut told);
        self.keep_told(repo, told.clone());
        told.to_value()
    }

    pub(super) fn take_told(&self, repo: &str, sent: &Value) {
        self.open_news();
        self.news.bursts.borrow_mut().remove(repo);
        let told = if sent.is_object() { Told::read(sent) } else { self.first_told(repo) };
        self.keep_told(repo, told);
        self.news.looked.set(None);
    }

    pub(super) fn tell_planners(&self, now: Instant) -> Option<Instant> {
        if self.moving_instance.borrow().is_some() || self.replica.borrow().me().is_empty() {
            return None;
        }
        self.open_news();
        let (rev, planners) = (self.replica.borrow().revision(), self.planners());
        let due = || self.news.bursts.borrow().values().filter_map(Burst::due).min();
        let fresh = self.news.looked.get().is_some_and(|(at, seen)| seen == rev && now < at + SYNC_EVERY) && *self.news.planners.borrow() == planners;
        if fresh && due().is_none_or(|at| at > now) {
            return due();
        }
        self.news.looked.set(Some((now, rev)));
        *self.news.planners.borrow_mut() = planners.clone();
        let mut repos: BTreeSet<String> = self.news.told.borrow().keys().cloned().collect();
        if let Some(core) = self.core.upgrade() {
            repos.extend(planners.iter().filter_map(|pane| project(core.pane(pane)?.cwd.as_deref())).map(|repo| repo.to_string_lossy().into_owned()));
        }
        for repo in repos {
            match self.ear(&repo, &planners) {
                Ear::Open => self.tell_news(&repo, now),
                Ear::Held => {}
                Ear::Gone => self.drop_told(&repo),
            }
        }
        due()
    }

    fn tell_news(&self, repo: &str, now: Instant) {
        let Some(mut told) = self.news.told.borrow().get(repo).cloned() else { return self.keep_told(repo, self.first_told(repo)) };
        let mut items = self.untold(repo, &mut told);
        self.keep_told(repo, told.clone());
        let due = {
            let mut bursts = self.news.bursts.borrow_mut();
            let burst = bursts.entry(repo.to_string()).or_default();
            burst.see(&items, now);
            burst.due()
        };
        if due.is_none_or(|at| at > now) {
            return;
        }
        let (text, told) = (desk_news::text(&mut items), self.settled_told(repo, told));
        let saved = self.db.atomically(|_| {
            let message = self.db.put_message(PLANNER, repo, desk_news::SENDER, &text, None, None)?;
            self.save_told(repo, &told)?;
            Ok(message)
        });
        match saved {
            Ok(message) => {
                log!("kanna-daemon: a message from {} waits for {PLANNER}", desk_news::SENDER);
                self.news.told.borrow_mut().insert(repo.to_string(), told);
                self.news.bursts.borrow_mut().remove(repo);
                self.waiting.borrow_mut().push(message);
                self.refill();
            }
            Err(error) => {
                log!("kanna-daemon: couldn't tell {repo}'s planner about its Desk: {error}");
                self.news.bursts.borrow_mut().remove(repo);
            }
        }
    }
}
