use super::*;

pub struct Candidate {
    pub entry: Entry,
    pub pane: Option<String>,
    pub on_desk: bool,
}

impl Tasks {
    pub fn merge_candidate(&self, reference: &str) -> Result<Candidate, KmuxError> {
        let id = self.resolve(reference)?.ok_or_else(|| not_found(reference))?;
        if let Some(entry) = self.entries.borrow().iter().find(|e| e.id == id).cloned() {
            let pane = entry.held.clone();
            return Ok(Candidate { entry, pane, on_desk: false });
        }
        let running = self.running.borrow().iter().find(|r| r.entry.id == id).map(|r| (r.entry.clone(), r.pane.clone(), r.place));
        let (entry, pane, place) = running.ok_or_else(|| KmuxError::new("not_found", format!("{} isn't on this machine's Desk or Shelf", self.short(&id))))?;
        Ok(Candidate { entry, pane: Some(pane), on_desk: place == Place::Desk })
    }

    pub fn queue_info(&self, entry: &Entry) -> Value {
        let Some(id) = entry.queued.as_deref() else { return Value::Null };
        let live = self.db.queued(true).unwrap_or_default();
        let Some(q) = live.iter().find(|q| q.id == id) else { return self.queue_info_elsewhere(id) };
        let line = |row: &crate::db::QueueRow| (row.state == "queued", row.doc.get("line").and_then(Value::as_f64).unwrap_or(row.queued_at));
        let before = |o: &&crate::db::QueueRow| o.repo == q.repo && o.id != q.id && line(o) < line(q);
        let ahead = live.iter().filter(before).count();
        let after = live.iter().filter(before).max_by(|a, b| line(a).partial_cmp(&line(b)).unwrap_or(std::cmp::Ordering::Equal)).map(|o| o.task.clone());
        let batched = q.state == "testing" && q.doc.get("batch").is_some_and(Value::is_string);
        let waiting = live.iter().filter(|o| o.repo == q.repo && o.state == "queued" && line(o) < line(q)).count();
        let batching = live.iter().any(|o| o.repo == q.repo && o.state == "testing" && o.doc.get("batch").is_some_and(Value::is_string));
        let of = |key: &str| q.doc.get(key).filter(|_| batched).cloned().unwrap_or(Value::Null);
        json!({
            "id": q.id,
            "position": ahead + 1,
            "state": q.state,
            "stage": q.doc.get("stage").cloned().unwrap_or(Value::Null),
            "label": q.doc.get("label").cloned().unwrap_or(Value::Null),
            "run": opt(q.run.as_deref()),
            "head": q.head,
            "merge": q.doc.get("merge").cloned().unwrap_or(Value::Null),
            "main": q.doc.get("main").cloned().unwrap_or(Value::Null),
            "since": num(q.doc.get("since").and_then(Value::as_f64).unwrap_or(q.queued_at)),
            "queuedAt": num(q.queued_at),
            "why": q.doc.get("why").cloned().unwrap_or(Value::Null),
            "needs": q.doc.get("needs").cloned().unwrap_or(Value::Null),
            "after": opt(after.as_deref()),
            "afterName": opt(after.and_then(|a| self.known(&a)).and_then(|e| e.name).as_deref()),
            "by": q.doc.get("by").cloned().unwrap_or(Value::Null),
            "batch": of("batch"),
            "place": of("place"),
            "of": of("of"),
            "in": of("in"),
            "suspect": of("suspect"),
            "suspects": of("suspects"),
            "next": if q.state == "queued" && batching { json!(waiting + 1) } else { Value::Null },
            "waits": q.doc.get("waits").filter(|_| q.state == "queued").cloned().unwrap_or(Value::Null),
        })
    }

    fn queue_info_elsewhere(&self, id: &str) -> Value {
        let replica = self.replica.borrow();
        let Some(record) = replica.record(id, super::queue_view::QUEUE_BIRTH) else {
            let lands = self.db.joins().unwrap_or_default().into_iter().find(|j| j.id == id).and_then(|j| j.doc.get("lands").and_then(Value::as_str).map(String::from));
            return json!({ "id": id, "state": "queued", "joining": opt(lands.as_deref()), "waits": opt(lands.map(|l| format!("waits to join the queue on {l}")).as_deref()) });
        };
        let line = |r: &crate::replica::Record| (r.text("state") == Some("queued"), r.get("doc")["line"].as_f64().or_else(|| r.get("queuedAt").as_f64()).unwrap_or(0.0));
        let key = record.text("landsKey");
        let live = |r: &&crate::replica::Record| matches!(r.text("state"), Some("queued" | "testing" | "landing"));
        let ahead = replica.queue_records().filter(live).filter(|r| r.task != record.task && r.text("landsKey") == key && r.text("project") == record.text("project") && line(r) < line(record)).count();
        let doc = record.get("doc");
        json!({
            "id": id,
            "position": ahead + 1,
            "state": record.text("state").unwrap_or("queued"),
            "stage": doc.get("stage").cloned().unwrap_or(Value::Null),
            "label": doc.get("label").cloned().unwrap_or(Value::Null),
            "head": record.get("head"),
            "queuedAt": record.get("queuedAt"),
            "since": doc.get("since").cloned().unwrap_or_else(|| record.get("queuedAt").clone()),
            "why": doc.get("why").cloned().unwrap_or(Value::Null),
            "needs": doc.get("needs").cloned().unwrap_or(Value::Null),
            "lands": record.get("lands"),
        })
    }

    pub fn queue_moved(&self) {
        self.changed();
    }

    pub fn short_of(&self, id: &str) -> String {
        self.short(id)
    }

    pub fn label_for(&self, id: &str) -> String {
        self.label(id)
    }

    pub fn enqueue(self: &Rc<Self>, candidate: Candidate, queue: &str, head: &str, by: Option<String>, settled: impl FnOnce() + 'static) {
        let id = candidate.entry.id.clone();
        let queued = queue.to_string();
        let acted = self.off_the_desk(&id, by.as_deref(), false);
        let change = Change::new("queued").by(by.as_deref()).with("queue", json!(queue));
        let entry = self.alter(&id, change, |e| {
            e.queued = Some(queued.clone());
            e.merge_failed = None;
            e.why = None;
            e.acted = acted.clone().or(e.acted.take());
        });
        let Some(entry) = entry else { return settled() };
        let entry = match entry.claimed.as_ref().is_some_and(|m| m.head == head) {
            true => entry,
            false => self.claim_for_merge(&entry, queue, head, by.as_deref()).unwrap_or(entry),
        };
        self.tell_planner(&entry, What::Queued, by.as_deref());
        self.changed();
        self.refill();
        let Some(pane) = candidate.pane.filter(|pane| self.core.upgrade().is_some_and(|core| core.pane(pane).is_some())) else { return settled() };
        if candidate.on_desk {
            let this = Rc::downgrade(self);
            return self.hold(pane.clone(), entry, Place::Desk, by.clone(), move |_, held| {
                if let Err(error) = held {
                    log!("kanna-daemon: {id} went into the merge queue but stays on the Desk: {}", error.message);
                }
                match this.upgrade() {
                    Some(this) => this.quit_for_queue(&pane, by, settled),
                    None => settled(),
                }
            });
        }
        self.quit_for_queue(&pane, by, settled);
    }

    fn claim_for_merge(&self, entry: &Entry, queue: &str, head: &str, by: Option<&str>) -> Option<Entry> {
        let branch = entry.folder.as_deref().and_then(branch_of).unwrap_or_default();
        let mark = Mark { head: head.to_string(), branch: branch.clone(), at: now(), queue: Some(queue.to_string()) };
        let change = Change::new("ready").by(by).with("head", json!(head)).with("branch", json!(branch)).with("queue", json!(queue));
        let claimed = self.alter(&entry.id, change, |e| e.claimed = Some(mark.clone()))?;
        log!("kanna-daemon: {} is ready at {head}: {queue} claims it", entry.id);
        Some(claimed)
    }

    fn quit_for_queue(self: &Rc<Self>, pane: &str, by: Option<String>, settled: impl FnOnce() + 'static) {
        let Some(core) = self.core.upgrade() else { return settled() };
        let close_tabs = {
            let weak = core.weak();
            let pane = pane.to_string();
            move || {
                let Some(core) = weak.upgrade() else { return settled() };
                let closing = pane.clone();
                core.handle(json!({ "cmd": "close", "args": { "task": pane, "tabs": true } }), move |reply| {
                    if let Some(error) = failed(&reply) {
                        log!("kanna-daemon: couldn't close {closing}'s tabs for the merge queue: {}", error.message);
                    }
                    settled();
                });
            }
        };
        if !alive(&core, pane) {
            return close_tabs();
        }
        let agent = self.pane_entry(pane).map_or_else(|| core.pane(pane).and_then(|p| p.command).unwrap_or_default(), |e| e.agent);
        let (this, weak, ending) = (Rc::downgrade(self), core.weak(), pane.to_string());
        let then = move |session: Option<String>| {
            let (Some(tasks), Some(core)) = (this.upgrade(), weak.upgrade()) else { return };
            tasks.keep_session(&ending, session);
            tasks.note(&ending, Change::new("stopped").by(Some("queue")));
            core.hang_up(&ending, move |_| close_tabs());
        };
        match by.as_deref() == Some(pane) {
            true => self.end_agent_after_turn(pane, &agent, then),
            false => self.end_agent(pane, &agent, then),
        }
    }

    pub fn landed(self: &Rc<Self>, id: &str) {
        log!("kanna-daemon: {id} landed from the merge queue, so it's Done");
        self.done(&json!({ "task": id, "by": "queue" }), self.unanswered());
    }

    pub fn landed_elsewhere(self: &Rc<Self>, id: &str, landed: Option<String>) {
        let hear = self.hear_main.borrow().clone().filter(|_| !self.landed_there.borrow().contains_key(id));
        if let Some((hear, entry)) = hear.zip(self.known(id)) {
            let (tell, heard) = tokio::sync::oneshot::channel();
            self.landed_there.borrow_mut().insert(id.to_string(), heard);
            crate::runtime::spawn("origin's main after a landing elsewhere", async move {
                if let Err(why) = hear(entry.repo.clone(), landed).await {
                    log!("kanna-daemon: {} landed on another machine, but {}'s main couldn't be fetched: {why}", entry.id, entry.repo);
                }
                let _ = tell.send(());
            });
        }
        self.landed(id);
    }

    pub fn merge_failed(self: &Rc<Self>, id: &str, queue: &str, failure: Value, text: &str) {
        let change = Change::new("merge failed").by(Some("queue")).with("queue", json!(queue)).with("why", failure.get("why").cloned().unwrap_or(Value::Null));
        let acted = self.merge_came_back(id);
        let entry = self.alter(id, change, |e| {
            drop_merge_claim(e);
            e.queued = None;
            e.acted = acted.clone().or(e.acted.take());
            e.merge_failed = Some(failure.clone());
        });
        let Some(entry) = entry else { return };
        if let Err(error) = self.post(id, Some(&entry.repo), queue, text) {
            log!("kanna-daemon: couldn't tell {id} its merge failed: {}", error.message);
        }
        self.tell_planner_saying(&entry, What::MergeFailed, Some("queue"), failure.get("why").and_then(Value::as_str).map(String::from));
        self.changed();
        self.refill();
    }

    pub fn has_workspace(&self, id: &str) -> bool {
        self.open_tasks().iter().any(|entry| entry.id == id && entry.workspace.is_some())
    }

    pub fn queue_needs(&self, id: &str, queue: &str, text: &str) {
        let Some(entry) = self.known(id) else { return };
        self.queue_says(&entry.repo, queue, text);
    }

    pub fn queue_says(&self, repo: &str, queue: &str, text: &str) {
        if self.planner_of(repo, &self.planners()).is_none() {
            return log!("kanna-daemon: no planner runs for {repo}, so only the Merge queue tab says what {queue} did: {text}");
        }
        if let Err(error) = self.post(PLANNER, Some(repo), queue, text) {
            log!("kanna-daemon: couldn't tell {repo}'s planner about {queue}: {}", error.message);
        }
    }

    pub fn unqueue(&self, id: &str, by: Option<&str>) {
        let change = Change::new("unqueued").by(by);
        let acted = self.off_the_desk(id, by, false);
        if self.alter(id, change, |e| {
            drop_merge_claim(e);
            e.queued = None;
            e.acted = acted.clone().or(e.acted.take());
        }).is_some() {
            self.changed();
        }
    }
}

fn drop_merge_claim(entry: &mut Entry) {
    if entry.queued.is_some() && entry.claimed.as_ref().is_some_and(|m| m.queue == entry.queued) {
        entry.claimed = None;
    }
}
