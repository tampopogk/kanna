use super::*;
use crate::db::JoinRow;
use crate::tasks::MergeCandidate as Candidate;
use std::collections::HashMap;

pub const LANDS_FILE: &str = ".kanna/pipelines/merge-queue.kojo";
const RESEND: f64 = 60.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Lands {
    pub name: String,
    pub key: String,
}

pub fn through_origin(pushed_before: bool, relayed: bool, has_origin: bool) -> bool {
    relayed && has_origin && !pushed_before
}

pub fn queue_ref(task: &str) -> String {
    format!("refs/kanna/queue/{task}")
}

pub fn valid_queue(id: &str) -> bool {
    id.len() == "queue-".len() + 8 && id.starts_with("queue-") && id["queue-".len()..].bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn joined(row: &QueueRow) -> bool {
    row.doc.get("joined") == Some(&Value::Bool(true))
}

pub fn lands_line(repo: &Path) -> Option<String> {
    let at = origin::heard(repo).map(|m| m.refname).or_else(|| origin::main_of(repo).map(|m| m.refname))?;
    let text = git(repo, &["show", &format!("{at}:{LANDS_FILE}")]).ok()?;
    kanna_pipe::parse(&text).ok()?.lands.map(|l| l.on)
}

pub fn resolve(on: &str, machines: &crate::replica::Roster, holders: &std::collections::BTreeMap<String, Vec<String>>) -> Result<Option<Lands>, String> {
    let peer = |name: &str| machines.peers.iter().find(|p| p.name == name).map(|p| Lands { name: p.name.clone(), key: p.key.clone() });
    if on == machines.me.name {
        return Ok(None);
    }
    if let Some(found) = peer(on) {
        return Ok(Some(found));
    }
    match holders.get(on).map(Vec::as_slice) {
        Some([one]) if *one == machines.me.name => Ok(None),
        Some([one]) => peer(one).map(Some).ok_or_else(|| format!("{LANDS_FILE} lands on {on}, which {one} declares, and {one} isn't one of your machines now")),
        Some(many) if many.len() > 1 => Err(format!("{LANDS_FILE} lands on {on}, and {} all declare it: name one machine", many.join(", "))),
        _ => Err(format!("{LANDS_FILE} lands on {on}, which isn't one of your machines or a role one of them declares")),
    }
}

impl Queue {
    pub(crate) fn lands_elsewhere(&self, repo: &Path) -> Result<Option<Lands>, KmuxError> {
        let Some(on) = lands_line(repo) else { return Ok(None) };
        let tasks = self.tasks()?;
        resolve(&on, &tasks.machines(), &tasks.holders()).map_err(|why| KmuxError::new("lands", why))
    }

    pub(crate) fn join_out(self: &Rc<Self>, candidate: Candidate, lands: Lands, head: String, doc: Value, said_main: &str) -> Result<Map, KmuxError> {
        let tasks = self.tasks()?;
        let entry = candidate.entry.clone();
        let short = tasks.short_of(&entry.id);
        let id = self.db.new_queue_id().map_err(failed)?;
        let mut doc = doc;
        patch(&mut doc, json!({ "lands": lands.name, "folder": entry.folder, "project": tasks.project_of(&entry.repo) }));
        let name = text(&doc, "name");
        let by = string(&doc, "by").map(String::from);
        let join = JoinRow { id: id.clone(), repo: entry.repo.clone(), task: entry.id.clone(), peer: lands.key.clone(), head: head.clone(), state: "waiting".into(), at: now(), doc };
        self.db.put_join(&join).map_err(failed)?;
        log!("kanna-daemon: {} joins the merge queue on {} as {id}, at {head}", entry.id, lands.name);
        tasks.enqueue(candidate, &id, &head, by, || {});
        self.soon.set(true);
        let away = tasks.is_away(&lands.key, Instant::now());
        let said = match away {
            false => format!("{short} \"{name}\" joins the merge queue on {}, where it lands: it lands on {said_main} once the tests pass there. Its agent quits now and its tabs close; if the tests fail it comes back to the Shelf here and its agent gets the log.", lands.name),
            true => format!("{short} \"{name}\" waits to join the merge queue: {}, where it lands, is offline. Its branch goes over and takes its place when {} is back; kanna task merge --cancel takes it back now.", lands.name, lands.name),
        };
        Ok(Map::from_iter([("queue".to_string(), json!(id)), ("task".to_string(), json!(entry.id)), ("lands".to_string(), json!(lands.name)), ("joining".to_string(), json!(true)), ("head".to_string(), json!(head)), ("said".to_string(), json!(said))]))
    }

    pub(crate) fn move_to_landing(self: &Rc<Self>) {
        let Some(tasks) = self.tasks.upgrade() else { return };
        let rows: Vec<QueueRow> = self.live.borrow().iter().filter(|q| !joined(q) && !origins::is_join(q) && q.state != "landing" && string(&q.doc, "batch").is_none()).cloned().collect();
        let mut checked: HashMap<String, Option<Lands>> = HashMap::new();
        for mut row in rows {
            let lands = checked.entry(row.repo.clone()).or_insert_with(|| self.lands_elsewhere(Path::new(&row.repo)).ok().flatten()).clone();
            let Some(lands) = lands else { continue };
            let Some(entry) = tasks.entry(&row.task) else { continue };
            log!("kanna-daemon: {} moves to the merge queue on {}, where its project lands now", row.id, lands.name);
            if let (Some(run), Some(runs)) = (row.run.clone(), self.runs.upgrade()) {
                runs.stop_owned(&run, "the queue lands on another machine now");
            }
            self.release_worker(&row, true);
            let mut doc = json!({ "message": row.doc["message"], "by": row.doc["by"], "branch": row.doc["branch"], "name": row.doc["name"], "attempt": 1 });
            patch(&mut doc, json!({ "lands": lands.name, "folder": entry.folder, "project": tasks.project_of(&entry.repo), "moved": true }));
            let join = JoinRow { id: row.id.clone(), repo: row.repo.clone(), task: row.task.clone(), peer: lands.key.clone(), head: row.head.clone(), state: "waiting".into(), at: now(), doc };
            if let Err(error) = self.db.put_join(&join) {
                log!("kanna-daemon: couldn't move {} to {}'s queue: {error}", row.id, lands.name);
                continue;
            }
            row.state = "cancelled".into();
            row.ended_at = Some(now());
            patch(&mut row.doc, json!({ "movedTo": lands.name }));
            if let Err(error) = self.db.put_queued(&row) {
                log!("kanna-daemon: couldn't save {}: {error}", row.id);
            }
            self.live.borrow_mut().retain(|q| q.id != row.id);
            tasks.queue_row_moved(&row.id, &lands.name, &lands.key);
            self.soon.set(true);
        }
    }

    pub(crate) fn step_joins(self: &Rc<Self>) {
        let Ok(joins) = self.db.joins() else { return };
        let Some(tasks) = self.tasks.upgrade() else { return };
        let now_at = now();
        for mut join in joins {
            if tasks.queue_record_from(&join.id, &join.peer) {
                join.state = "joined".into();
                let _ = self.db.put_join(&join);
                continue;
            }
            if tasks.is_away(&join.peer, Instant::now()) {
                continue;
            }
            let sent = join.doc.get("sentAt").and_then(Value::as_f64);
            if join.state == "sent" && sent.is_some_and(|at| now_at - at < RESEND) {
                self.retry_at(Instant::now() + Duration::from_secs(RESEND as u64));
                continue;
            }
            join.state = "sent".into();
            patch(&mut join.doc, json!({ "sentAt": now_at }));
            let _ = self.db.put_join(&join);
            let me = tasks.machines().me;
            let args = json!({
                "queueJoin": join.id, "project": join.doc["project"], "task": join.task, "head": join.head, "branch": join.doc["branch"],
                "message": join.doc["message"], "by": join.doc["by"], "name": join.doc["name"], "from": me.name, "fromKey": me.key,
            });
            match through_origin(join.doc.get("pushedAt").is_some(), tasks.relayed(&join.peer), origin::main_of(Path::new(&join.repo)).is_some()) {
                true => self.send_pushed(join, args),
                false => self.send_bundle(&join, args),
            }
            self.retry_at(Instant::now() + Duration::from_secs(RESEND as u64));
        }
    }

    fn sent(self: &Rc<Self>, id: &str) -> Box<dyn FnOnce(Result<Value, String>)> {
        let weak = Rc::downgrade(self);
        let id = id.to_string();
        Box::new(move |result| {
            let Some(this) = weak.upgrade() else { return };
            if let Err(why) = result {
                log!("kanna-daemon: {id} didn't join the merge queue yet: {why}");
                this.join_refused(&id, &why);
            }
            this.soon.set(true);
        })
    }

    fn drop_pushed(self: &Rc<Self>, join: &JoinRow) {
        if join.doc.get("pushedRef").is_none() {
            return;
        }
        let (remote, folder, refname) = (self.origins.remote(), PathBuf::from(text(&join.doc, "folder")), queue_ref(&join.task));
        crate::runtime::spawn("a merge's ref on origin", async move {
            let dropping = refname.clone();
            if let Some(Err(why)) = crate::runtime::off_loop(move || remote.drop_ref(&folder, &dropping)).await {
                log!("kanna-daemon: couldn't delete {refname} on origin: {why}");
            }
        });
    }

    fn send_bundle(self: &Rc<Self>, join: &JoinRow, args: Value) {
        self.drop_pushed(join);
        let Some(tasks) = self.tasks.upgrade() else { return };
        let folder = PathBuf::from(text(&join.doc, "folder"));
        let base = origin::heard(Path::new(&join.repo)).map(|m| m.head);
        tasks.send_join(&join.peer, &join.id, args, &folder, &text(&join.doc, "branch"), base, self.sent(&join.id));
    }

    fn send_pushed(self: &Rc<Self>, join: JoinRow, mut args: Value) {
        let (remote, folder, head, refname) = (self.origins.remote(), PathBuf::from(text(&join.doc, "folder")), join.head.clone(), queue_ref(&join.task));
        let weak = Rc::downgrade(self);
        crate::runtime::spawn("a merge's push to origin", async move {
            let pushing = refname.clone();
            let pushed = crate::runtime::off_loop(move || remote.put_ref(&folder, &head, &pushing)).await;
            let Some(this) = weak.upgrade() else { return };
            let Ok(mut joins) = this.db.joins() else { return };
            let Some(mut join) = joins.drain(..).find(|j| j.id == join.id) else {
                if matches!(pushed, Some(Ok(()))) {
                    let mut gone = join.clone();
                    patch(&mut gone.doc, json!({ "pushedRef": refname }));
                    this.drop_pushed(&gone);
                }
                return;
            };
            patch(&mut join.doc, json!({ "pushedAt": now(), "pushedRef": if matches!(pushed, Some(Ok(()))) { json!(refname) } else { Value::Null } }));
            let _ = this.db.put_join(&join);
            let Some(tasks) = this.tasks.upgrade() else { return };
            match pushed {
                Some(Ok(())) => {
                    log!("kanna-daemon: {} pushed {} to origin as {refname} for the merge queue on its landing machine", join.task, short(&join.head));
                    args["ref"] = json!(refname);
                    tasks.send_join_ref(&join.peer, args, this.sent(&join.id));
                }
                failed => {
                    let why = failed.map_or_else(|| "the push was cut short".to_string(), |r| r.err().unwrap_or_default());
                    log!("kanna-daemon: {}'s push to origin failed, so its branch goes over the link: {why}", join.task);
                    this.send_bundle(&join, args);
                }
            }
        });
    }

    fn retry_at(&self, at: Instant) {
        if self.retry.get().is_none_or(|t| t > at) {
            self.retry.set(Some(at));
        }
    }

    fn join_refused(&self, id: &str, why: &str) {
        let Ok(joins) = self.db.joins() else { return };
        let Some(mut join) = joins.into_iter().find(|j| j.id == id) else { return };
        join.state = "waiting".into();
        patch(&mut join.doc, json!({ "error": why, "sentAt": now() }));
        let _ = self.db.put_join(&join);
    }

    pub(crate) fn take_join(self: &Rc<Self>, args: &Value, bundled: bool) -> Result<Map, KmuxError> {
        let tasks = self.tasks()?;
        let file = string(args, "file").filter(|_| bundled).unwrap_or_default().to_string();
        if !bundled && string(args, "ref").is_none() {
            return Err(KmuxError::new("bad_request", "a join over the link names the ref it pushed to origin"));
        }
        let gone = |reply: Result<Map, KmuxError>| {
            let _ = fs::remove_file(&file);
            reply
        };
        let Some(id) = string(args, "queueJoin").filter(|id| valid_queue(id)).map(String::from) else { return gone(Err(KmuxError::new("bad_request", "a join names its queue entry as queue-XXXXXXXX"))) };
        let task = string(args, "task").unwrap_or_default().to_string();
        if !crate::tasks::valid_task(&task) {
            return gone(Err(KmuxError::new("bad_request", format!("\"{task}\" isn't a task ID"))));
        }
        let head = string(args, "head").unwrap_or_default().to_string();
        if head.len() != 40 || !head.bytes().all(|b| b.is_ascii_hexdigit()) {
            return gone(Err(KmuxError::new("bad_request", format!("\"{head}\" isn't a commit"))));
        }
        if self.live.borrow().iter().any(|q| q.id == id) {
            return gone(Ok(Map::from_iter([("queue".to_string(), json!(id)), ("state".to_string(), json!("joined"))])));
        }
        if let Some(ended) = self.db.queued(false).unwrap_or_default().into_iter().find(|q| q.id == id) {
            return gone(Err(KmuxError::new("ended", format!("{id} already ended here: {}", ended.state))));
        }
        let project = string(args, "project").unwrap_or_default();
        let repo = tasks.clone_here(project).ok_or_else(|| KmuxError::new("no_clone", format!("{} has no clone of {project}", tasks.machines().me.name)));
        let repo = match repo {
            Ok(repo) => repo,
            Err(error) => return gone(Err(error)),
        };
        if let Some(lands) = self.lands_elsewhere(Path::new(&repo)).ok().flatten() {
            return gone(Err(KmuxError::new("lands_elsewhere", format!("this queue lands on {} now", lands.name))));
        }
        let branch = string(args, "branch").unwrap_or_default().to_string();
        if !crate::tasks::valid_branch(Path::new(&repo), &branch) {
            return gone(Err(KmuxError::new("bad_request", format!("\"{branch}\" isn't a branch name"))));
        }
        let inbound = format!("refs/kanna/queue-in/{task}");
        if let Some(pushed) = string(args, "ref") {
            if pushed != queue_ref(&task) {
                return Err(KmuxError::new("bad_request", format!("a join's ref is {}, not \"{pushed}\"", queue_ref(&task))));
            }
            let (remote, path, pushed, into, args) = (self.origins.remote(), PathBuf::from(&repo), pushed.to_string(), inbound.clone(), args.clone());
            let weak = Rc::downgrade(self);
            crate::runtime::spawn("a merge's fetch from origin", async move {
                let fetching = (path.clone(), pushed.clone(), into.clone());
                let fetched = crate::runtime::off_loop(move || remote.take_ref(&fetching.0, &fetching.1, &fetching.2)).await;
                let Some(this) = weak.upgrade() else { return };
                match fetched {
                    Some(Ok(())) => {
                        let id = string(&args, "queueJoin").unwrap_or_default().to_string();
                        if let Err(error) = this.accept_join(&repo, &args, &into) {
                            log!("kanna-daemon: {id} couldn't join the merge queue: {}", error.message);
                        }
                    }
                    failed => log!("kanna-daemon: couldn't fetch {pushed} from origin for the merge queue: {}", failed.map_or_else(|| "cut short".to_string(), |r| r.err().unwrap_or_default())),
                }
            });
            return Ok(Map::from_iter([("queue".to_string(), json!(id)), ("state".to_string(), json!("fetching"))]));
        }
        if file.is_empty() {
            return Err(KmuxError::new("bad_request", "a join's bundle didn't come with it"));
        }
        let fetched = git(Path::new(&repo), &["fetch", "--no-tags", "--quiet", &file, &format!("+refs/heads/{branch}:{inbound}")]);
        let _ = fs::remove_file(&file);
        fetched.map_err(|why| failed(format!("couldn't take {task}'s branch from its bundle: {why}")))?;
        self.accept_join(&repo, args, &inbound)
    }

    fn accept_join(self: &Rc<Self>, repo: &str, args: &Value, inbound: &str) -> Result<Map, KmuxError> {
        let id = string(args, "queueJoin").unwrap_or_default().to_string();
        let task = string(args, "task").unwrap_or_default().to_string();
        let head = string(args, "head").unwrap_or_default().to_string();
        let branch = string(args, "branch").unwrap_or_default().to_string();
        let repo = repo.to_string();
        if self.live.borrow().iter().any(|q| q.id == id) {
            return Ok(Map::from_iter([("queue".to_string(), json!(id)), ("state".to_string(), json!("joined"))]));
        }
        if let Some(ended) = self.db.queued(false).map_err(failed)?.into_iter().find(|q| q.id == id) {
            let _ = git(Path::new(&repo), &["update-ref", "-d", inbound]);
            return Err(KmuxError::new("ended", format!("{id} already ended here: {}", ended.state)));
        }
        let tasks = self.tasks()?;
        let at = git(Path::new(&repo), &["rev-parse", "--verify", inbound]).map_err(failed)?;
        if at != head {
            return Err(failed(format!("{task}'s branch came at {at}, not the head {head} it was merged at")));
        }
        let doc = json!({
            "message": args["message"], "by": args["by"], "branch": branch, "name": args["name"], "attempt": 1,
            "from": args["from"], "fromKey": args["fromKey"], "joined": true, "settled": true, "inbound": inbound, "pushed": opt(string(args, "ref")),
        });
        let row = QueueRow { id: id.clone(), repo: repo.clone(), task: task.clone(), head: head.clone(), state: "queued".into(), queued_at: now(), ended_at: None, run: None, doc };
        self.db.put_queued(&row).map_err(failed)?;
        self.live.borrow_mut().push(row.clone());
        log!("kanna-daemon: {task} joins {repo}'s merge queue from {} as {id}, at {head}", text(&row.doc, "from"));
        tasks.publish_queue_row(&repo, &self.row_shown(&row));
        self.soon.set(true);
        Ok(Map::from_iter([("queue".to_string(), json!(id)), ("state".to_string(), json!("joined"))]))
    }

    pub(crate) fn records_moved(self: &Rc<Self>) {
        let Some(tasks) = self.tasks.upgrade() else { return };
        for (task, queue) in tasks.queued_tasks() {
            if self.live.borrow().iter().any(|q| q.id == queue) {
                continue;
            }
            let Some(record) = tasks.queue_record(&queue) else { continue };
            match record["state"].as_str() {
                Some("landed") => tasks.landed_elsewhere(&task, record["doc"]["landed"].as_str().map(String::from)),
                Some("failed") => {
                    let doc = &record["doc"];
                    let failure = doc.get("failure").cloned().unwrap_or_else(|| json!({ "why": doc["why"], "queue": queue }));
                    let said = doc["said"].as_str().map(String::from).unwrap_or_else(|| format!("\"{}\" didn't merge: {}.", text(doc, "name"), text(doc, "why")));
                    tasks.merge_failed(&task, &queue, failure, &said);
                }
                Some("cancelled") => tasks.unqueue(&task, Some("queue")),
                _ => {}
            }
        }
    }

    pub(crate) fn cancel_elsewhere(self: &Rc<Self>, task: &str, queue: &str, by: &str) -> Result<Map, KmuxError> {
        let tasks = self.tasks()?;
        if let Some(mut join) = self.db.joins().unwrap_or_default().into_iter().find(|j| j.id == queue) {
            if !tasks.queue_record_from(queue, &join.peer) {
                let sent = join.state == "sent";
                join.state = "cancelled".into();
                self.db.put_join(&join).map_err(failed)?;
                if sent {
                    tasks.ask_cancel(&join.peer, queue, by);
                }
                self.drop_pushed(&join);
                tasks.unqueue(task, Some(by));
                return Ok(Map::from_iter([("queue".to_string(), json!(queue)), ("task".to_string(), json!(task)), ("state".to_string(), json!("cancelled"))]));
            }
        }
        let record = tasks.queue_record(queue).ok_or_else(|| KmuxError::new("not_queued", format!("{} isn't in the merge queue", tasks.short_of(task))))?;
        let key = record["landsKey"].as_str().unwrap_or_default().to_string();
        let name = record["lands"].as_str().unwrap_or_default().to_string();
        if tasks.is_away(&key, Instant::now()) {
            tasks.ask_cancel_later(queue, by);
            return Ok(Map::from_iter([("queue".to_string(), json!(queue)), ("task".to_string(), json!(task)), ("state".to_string(), json!("cancelling")), ("said".to_string(), json!(format!("Taking it out when {name} is back: the queue is there. If it lands first, it has landed.")))]));
        }
        tasks.ask_cancel(&key, queue, by);
        Ok(Map::from_iter([("queue".to_string(), json!(queue)), ("task".to_string(), json!(task)), ("state".to_string(), json!("cancelling")), ("said".to_string(), json!(format!("Taking it out of the queue on {name}.")))]))
    }

    pub(crate) fn cancel_entry(self: &Rc<Self>, queue: &str, by: &str) -> Result<Map, KmuxError> {
        let found = self.live.borrow().iter().find(|q| q.id == queue).cloned();
        let Some(row) = found else {
            if !valid_queue(queue) || self.db.queued(false).map_err(failed)?.iter().any(|q| q.id == queue) {
                return Err(KmuxError::new("not_queued", format!("{queue} isn't in this machine's merge queue")));
            }
            let withdrawn = QueueRow { id: queue.to_string(), repo: String::new(), task: String::new(), head: String::new(), state: "cancelled".into(), queued_at: now(), ended_at: Some(now()), run: None, doc: json!({ "withdrawn": true, "by": by }) };
            self.db.put_queued(&withdrawn).map_err(failed)?;
            log!("kanna-daemon: {queue} is taken out before it joined, so it won't join");
            return Ok(Map::from_iter([("queue".to_string(), json!(queue)), ("state".to_string(), json!("cancelled"))]));
        };
        self.take_out(&row.id, by);
        Ok(Map::from_iter([("queue".to_string(), json!(row.id)), ("state".to_string(), json!("cancelled"))]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::replica::{Peer, Roster};
    use std::collections::BTreeMap;

    fn roster() -> Roster {
        Roster { me: Peer { key: "k-mbp".into(), name: "mbp".into() }, peers: vec![Peer { key: "k-studio".into(), name: "studio".into() }] }
    }

    #[test]
    fn lands_names_this_machine_another_or_a_role_one_machine_declares() {
        let none = BTreeMap::new();
        assert_eq!(resolve("mbp", &roster(), &none), Ok(None));
        assert_eq!(resolve("studio", &roster(), &none), Ok(Some(Lands { name: "studio".into(), key: "k-studio".into() })));
        let holders = BTreeMap::from([("release".to_string(), vec!["studio".to_string()]), ("mac".to_string(), vec!["mbp".to_string(), "studio".to_string()]), ("own".to_string(), vec!["mbp".to_string()])]);
        assert_eq!(resolve("release", &roster(), &holders), Ok(Some(Lands { name: "studio".into(), key: "k-studio".into() })));
        assert_eq!(resolve("own", &roster(), &holders), Ok(None));
        assert_eq!(resolve("mac", &roster(), &holders), Err(format!("{LANDS_FILE} lands on mac, and mbp, studio all declare it: name one machine")));
        assert_eq!(resolve("r720", &roster(), &holders), Err(format!("{LANDS_FILE} lands on r720, which isn't one of your machines or a role one of them declares")));
    }

    #[test]
    fn an_entry_taken_out_before_its_branch_arrives_never_joins() {
        let dir = std::env::temp_dir().join(format!("kanna-withdrawn-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let queue = Rc::new(Queue::open(Rc::new(crate::db::Db::open(&dir).unwrap()), std::rc::Weak::new(), std::rc::Weak::new()));
        assert_eq!(queue.cancel_entry("queue-0000abcd", "user").unwrap()["state"], "cancelled");
        let refused = queue.accept_join(&dir.to_string_lossy(), &json!({ "queueJoin": "queue-0000abcd", "task": "task-0000abcd" }), "refs/kanna/queue-in/task-0000abcd").unwrap_err();
        assert_eq!(refused.code, "ended");
        assert!(queue.cancel_entry("queue-0000abcd", "user").is_err(), "a second take out finds nothing to take out");
        assert!(queue.cancel_entry("queue-../x", "user").is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_branch_goes_through_origin_only_over_the_relay_and_once() {
        assert!(through_origin(false, true, true));
        assert!(!through_origin(false, false, true), "a direct link takes the bundle");
        assert!(!through_origin(false, true, false), "no origin, no push");
        assert!(!through_origin(true, true, true), "a join sent again after a push takes the bundle");
    }

    #[test]
    fn a_join_names_its_entry_as_the_queue_names_them() {
        assert!(valid_queue("queue-46ff2d90"));
        for bad in ["queue-", "queue-46ff2d9", "queue-46ff2d90a", "queue-../../x", "queue-46ff2d9g", "task-46ff2d90"] {
            assert!(!valid_queue(bad), "{bad}");
        }
    }

    #[test]
    fn lands_is_read_from_origin_s_main_as_last_heard_never_the_branch() {
        let lab = crate::origin::tests::lab("lands-line");
        let repo = &lab.repo;
        crate::origin::tests::sh(repo, &format!("mkdir -p .kanna/pipelines && printf 'lands = on studio\\nt = run true\\n' > {LANDS_FILE} && git add -A && git commit -qm lands && git push -q origin HEAD:main && git fetch -q origin"));
        assert_eq!(lands_line(repo).as_deref(), Some("studio"));
        crate::origin::tests::sh(repo, &format!("printf 'lands = on mbp\\nt = run true\\n' > {LANDS_FILE} && git commit -qam elsewhere"));
        assert_eq!(lands_line(repo).as_deref(), Some("studio"));
    }
}
