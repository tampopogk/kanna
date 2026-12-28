use super::*;
use crate::replica::Record;

pub const QUEUE_BIRTH: &str = "queue";
pub const RECENT: usize = 8;
const LIVE: &[&str] = &["queued", "testing", "landing"];
const SEEN: &str = "queueSeen:";

impl Tasks {
    pub fn publish_queue_row(&self, repo: &str, row: &Value) {
        let Some(id) = row["id"].as_str() else { return };
        let Some(project) = identity(repo) else { return };
        let machines = self.machines();
        if machines.me.key.is_empty() {
            return;
        }
        let from = row["doc"]["from"].as_str().map(String::from).unwrap_or_else(|| machines.me.name.clone());
        let mut fields: Vec<(&str, Value)> = vec![("project", json!(project)), ("lands", json!(machines.me.name)), ("landsKey", json!(machines.me.key)), ("from", json!(from))];
        for key in ["task", "head", "state", "queuedAt", "endedAt", "run", "terminal", "offOrigin", "doc"] {
            fields.push((key, row.get(key).cloned().unwrap_or(Value::Null)));
        }
        let written = self.replica.borrow_mut().write(&self.db, id, QUEUE_BIRTH, &fields);
        match written {
            Ok(0) => return,
            Ok(_) => {}
            Err(error) => return log!("kanna-daemon: couldn't keep {id} as a record in {}: {error}", db::FILE),
        }
        let seen = format!("{SEEN}{}", machines.me.key);
        self.write_project(&project, &[(seen.as_str(), json!(now_secs()))]);
        self.sync_at.set(Instant::now());
    }

    pub fn queue_row_moved(&self, queue: &str, lands: &str, key: &str) {
        let written = self.replica.borrow_mut().write(&self.db, queue, QUEUE_BIRTH, &[("lands", json!(lands)), ("landsKey", json!(key)), ("state", json!("queued")), ("run", Value::Null), ("terminal", Value::Null)]);
        if let Err(error) = written {
            log!("kanna-daemon: couldn't keep {queue} as moving to {lands}: {error}");
        }
        self.sync_at.set(Instant::now());
    }

    pub fn queue_view(&self, repo: &str) -> Value {
        let Some(project) = identity(repo) else { return view(vec![], &[], "", &|_| None) };
        let replica = self.replica.borrow();
        let records: Vec<Record> = replica.queue_records().filter(|r| r.text("project") == Some(project.as_str())).cloned().collect();
        drop(replica);
        let machines = self.machines();
        let seen = self.project_seen(&project);
        let away = |key: &str| -> Option<Option<f64>> {
            if key == machines.me.key {
                return None;
            }
            self.is_offline(key).then(|| seen.get(key).copied())
        };
        view(records, &machines.peers, &machines.me.key, &away)
    }

    pub(crate) fn queue_hooked(&self, action: &str, args: &Value) -> Result<Map, KmuxError> {
        let hook = self.queue_hook.borrow().clone();
        match hook {
            Some(hook) => hook(action, args),
            None => Err(KmuxError::new("no_queue", "this daemon's merge queue isn't open yet")),
        }
    }

    pub fn project_of(&self, repo: &str) -> Option<String> {
        identity(repo)
    }

    pub fn clone_here(&self, project: &str) -> Option<String> {
        self.clone_of(project).or_else(|| self.clones().into_iter().find(|repo| crate::projects::identity_off_loop(Path::new(repo)).as_deref() == Some(project)))
    }

    pub fn queue_record(&self, queue: &str) -> Option<Value> {
        self.replica.borrow().record(queue, QUEUE_BIRTH).map(Record::to_value)
    }

    pub fn queue_record_from(&self, queue: &str, peer: &str) -> bool {
        self.replica.borrow().record(queue, QUEUE_BIRTH).and_then(|r| r.written("state")).is_some_and(|at| at.device == peer)
    }

    pub fn queued_tasks(&self) -> Vec<(String, String)> {
        self.entries.borrow().iter().filter_map(|e| Some((e.id.clone(), e.queued.clone()?))).collect()
    }

    pub fn send_join(&self, peer: &str, id: &str, args: Value, folder: &Path, branch: &str, base: Option<String>, then: Box<dyn FnOnce(Result<Value, String>)>) {
        let out = crate::transfer::outbox(&self.state).join(format!("{id}.bin"));
        let made = fs::create_dir_all(crate::transfer::outbox(&self.state)).map_err(|e| e.to_string()).and_then(|_| crate::transfer::bundle(folder, branch, &base.into_iter().collect::<Vec<_>>(), &out));
        if let Err(why) = made {
            return then(Err(format!("its branch couldn't be bundled: {why}")));
        }
        self.send_payload_then(peer, id, args, out, Box::new(move |_, reply| then(reply)));
    }

    pub fn relayed(&self, peer: &str) -> bool {
        self.link_path.borrow().as_ref().and_then(|path| path(peer)).as_deref() == Some("relay")
    }

    pub fn send_join_ref(&self, peer: &str, mut args: Value, then: Box<dyn FnOnce(Result<Value, String>)>) {
        args["action"] = json!("queue-join");
        self.ask_peer(peer, args, move |_, reply| then(reply));
    }

    pub fn ask_cancel(&self, key: &str, queue: &str, by: &str) {
        let (queue_id, by_whom) = (queue.to_string(), by.to_string());
        self.cancels.borrow_mut().insert(queue.to_string(), by.to_string());
        self.ask_peer(key, json!({ "action": "queue-take-out", "queue": queue, "by": by }), move |tasks, reply| {
            match reply {
                Ok(_) => {
                    tasks.cancels.borrow_mut().remove(&queue_id);
                }
                Err(why) => log!("kanna-daemon: couldn't take {queue_id} out for {by_whom} yet: {why}"),
            }
        });
    }

    pub fn ask_cancel_later(&self, queue: &str, by: &str) {
        self.cancels.borrow_mut().insert(queue.to_string(), by.to_string());
    }

    pub fn resend_cancels(&self) {
        let now = Instant::now();
        let waiting: Vec<(String, String)> = self.cancels.borrow().iter().map(|(q, b)| (q.clone(), b.clone())).collect();
        for (queue, by) in waiting {
            let Some(record) = self.queue_record(&queue) else { continue };
            if !matches!(record["state"].as_str(), Some("queued" | "testing")) {
                self.cancels.borrow_mut().remove(&queue);
                continue;
            }
            let key = record["landsKey"].as_str().unwrap_or_default().to_string();
            if !self.is_away(&key, now) {
                self.ask_cancel(&key, &queue, &by);
            }
        }
    }

    fn project_seen(&self, project: &str) -> HashMap<String, f64> {
        let task = format!("project:{project}");
        let replica = self.replica.borrow();
        let Some(record) = replica.record(&task, "project") else { return HashMap::new() };
        record.keys_after(SEEN).into_iter().filter_map(|key| Some((key.to_string(), record.get(&format!("{SEEN}{key}")).as_f64()?))).collect()
    }
}

pub fn view(records: Vec<Record>, peers: &[crate::replica::Peer], me: &str, away: &dyn Fn(&str) -> Option<Option<f64>>) -> Value {
    let mut groups: Vec<(String, String, Vec<Value>)> = Vec::new();
    let mut ended: Vec<Value> = Vec::new();
    for record in &records {
        let row = row_of(record);
        let state = record.text("state").unwrap_or_default();
        if !LIVE.contains(&state) {
            if matches!(state, "landed" | "failed") {
                ended.push(row);
            }
            continue;
        }
        let key = record.text("landsKey").unwrap_or_default().to_string();
        let name = peers.iter().find(|p| p.key == key).map(|p| p.name.clone()).or_else(|| record.text("lands").map(String::from)).unwrap_or_default();
        match groups.iter_mut().find(|(k, _, _)| *k == key) {
            Some((_, _, rows)) => rows.push(row),
            None => groups.push((key, name, vec![row])),
        }
    }
    let line = |row: &Value| (row["state"] == "queued", row["doc"]["line"].as_f64().or_else(|| row["queuedAt"].as_f64()).unwrap_or(0.0));
    let mut live = 0;
    let mut grouped: Vec<Value> = groups
        .into_iter()
        .map(|(key, machine, mut rows)| {
            rows.sort_by(|a, b| line(a).partial_cmp(&line(b)).unwrap_or(std::cmp::Ordering::Equal));
            live += rows.len();
            let gone = away(&key);
            json!({ "machine": machine, "key": key, "here": key == me, "away": gone.is_some(), "since": gone.flatten().map_or(Value::Null, num), "rows": rows })
        })
        .collect();
    grouped.sort_by(|a, b| a["machine"].as_str().cmp(&b["machine"].as_str()));
    ended.sort_by(|a, b| b["endedAt"].as_f64().unwrap_or(0.0).total_cmp(&a["endedAt"].as_f64().unwrap_or(0.0)));
    ended.truncate(RECENT);
    json!({ "live": live, "groups": grouped, "recent": ended })
}

fn row_of(record: &Record) -> Value {
    let mut row = json!({ "id": record.task });
    for key in ["task", "head", "state", "queuedAt", "endedAt", "run", "terminal", "offOrigin", "doc", "lands", "from"] {
        row[key] = record.get(key).clone();
    }
    row
}

fn now_secs() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::replica::{Op, Replica};

    fn records(rows: &[(&str, &str, &str, f64)]) -> Vec<Record> {
        let mut replica = Replica::empty();
        let mut ops: Vec<Op> = Vec::new();
        for (id, lands, state, at) in rows {
            ops.extend(replica.stage(id, QUEUE_BIRTH, &[("project", json!("url:x")), ("lands", json!(lands)), ("landsKey", json!(format!("key-{lands}"))), ("state", json!(state)), ("queuedAt", json!(at)), ("endedAt", if LIVE.contains(state) { Value::Null } else { json!(at + 1.0) }), ("doc", json!({ "name": id }))]));
        }
        replica.applied(&ops);
        replica.queue_records().cloned().collect()
    }

    #[test]
    fn the_count_is_the_live_rows_on_every_machine_and_ended_rows_aren_t_counted() {
        let found = view(records(&[("queue-1", "studio", "testing", 1.0), ("queue-2", "studio", "queued", 2.0), ("queue-3", "mbp", "queued", 3.0), ("queue-4", "studio", "landed", 0.5), ("queue-5", "studio", "cancelled", 0.2)]), &[], "", &|_| None);
        let shown: usize = found["groups"].as_array().unwrap().iter().map(|g| g["rows"].as_array().unwrap().len()).sum();
        assert_eq!(found["live"], 3);
        assert_eq!(found["live"].as_u64(), Some(shown as u64));
        assert_eq!(found["recent"].as_array().unwrap().iter().map(|r| r["id"].as_str().unwrap()).collect::<Vec<_>>(), vec!["queue-4"]);
        assert_eq!(found["groups"].as_array().unwrap().iter().map(|g| g["machine"].as_str().unwrap()).collect::<Vec<_>>(), vec!["mbp", "studio"]);
    }

    #[test]
    fn a_running_entry_comes_before_those_waiting_and_waiting_ones_keep_their_order() {
        let found = view(records(&[("queue-b", "studio", "queued", 2.0), ("queue-a", "studio", "queued", 1.0), ("queue-c", "studio", "testing", 3.0)]), &[], "", &|_| None);
        let ids: Vec<&str> = found["groups"][0]["rows"].as_array().unwrap().iter().map(|r| r["id"].as_str().unwrap()).collect();
        assert_eq!(ids, vec!["queue-c", "queue-a", "queue-b"]);
    }

    #[test]
    fn a_landing_machine_away_keeps_its_rows_and_count_marked_away() {
        let found = view(records(&[("queue-1", "studio", "testing", 1.0)]), &[], "", &|key| (key == "key-studio").then_some(Some(1700.0)));
        assert_eq!(found["live"], 1);
        assert_eq!(found["groups"][0]["away"], true);
        assert_eq!(found["groups"][0]["since"], 1700.0);
        assert_eq!(found["groups"][0]["rows"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn only_the_last_eight_ended_rows_are_recent_newest_first() {
        let rows: Vec<(String, f64)> = (0..12).map(|n| (format!("queue-{n:02}"), n as f64)).collect();
        let list: Vec<(&str, &str, &str, f64)> = rows.iter().map(|(id, at)| (id.as_str(), "studio", if *at as usize % 2 == 0 { "landed" } else { "failed" }, *at)).collect();
        let found = view(records(&list), &[], "", &|_| None);
        let recent: Vec<&str> = found["recent"].as_array().unwrap().iter().map(|r| r["id"].as_str().unwrap()).collect();
        assert_eq!(recent.len(), RECENT);
        assert_eq!(recent[0], "queue-11");
        assert_eq!(found["live"], 0);
    }
}
