use super::settle::{self, Outcome, Tried};
use super::*;
use crate::db::{BatchRow, TestRow};
use crate::runs::{Ended, Entered, BASE};

pub const BASE_VAR: &str = "KANNA_MERGE_BASE";

pub const ENTRIES_VAR: &str = "KANNA_MERGE_ENTRIES";

pub const BATCH_VAR: &str = "KANNA_MERGE_BATCH";

pub const TASK_VAR: &str = "KANNA_MERGE_TASK";

pub const BRANCH_VAR: &str = "KANNA_MERGE_BRANCH";

pub const NAME_VAR: &str = "KANNA_MERGE_NAME";

const ENTRIES_FOLDER: &str = "kanna/merge-queue/entries";

const KEPT_TESTS: usize = 60;

const GATHER: f64 = 3.0;

const RECENT_BATCHES: i64 = 6;

pub const IN: &str = "in";

pub const ASIDE: &str = "aside";

pub const LANDED: &str = "landed";

pub const BACK: &str = "back";

pub const NEXT: &str = "next";

pub const OUT: &str = "out";

const BATCH_RESOLVE_TEXT: &str = include_str!("../merge_queue/resolve_batch.md");

const BATCH_JUDGE_TEXT: &str = include_str!("../merge_queue/judge_batch.md");

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Member {
    pub queue: String,
    pub task: String,
    pub name: String,
    pub branch: String,
    pub head: String,
    pub message: String,
    pub state: String,
    pub merge: Option<String>,
    pub why: Option<String>,
    pub put: bool,
    pub resolved: bool,
}

impl Member {
    fn of(row: &QueueRow) -> Member {
        Member { queue: row.id.clone(), task: row.task.clone(), name: text(&row.doc, "name"), branch: text(&row.doc, "branch"), head: row.head.clone(), message: text(&row.doc, "message"), state: IN.into(), ..Member::default() }
    }

    fn to_value(&self) -> Value {
        json!({ "queue": self.queue, "task": self.task, "name": self.name, "branch": self.branch, "head": self.head, "message": self.message, "state": self.state, "merge": opt(self.merge.as_deref()), "why": opt(self.why.as_deref()), "put": self.put, "resolved": self.resolved })
    }

    fn from_value(value: &Value) -> Member {
        Member {
            queue: text(value, "queue"),
            task: text(value, "task"),
            name: text(value, "name"),
            branch: text(value, "branch"),
            head: text(value, "head"),
            message: text(value, "message"),
            state: text(value, "state"),
            merge: string(value, "merge").map(String::from),
            why: string(value, "why").map(String::from),
            put: value.get("put") == Some(&Value::Bool(true)),
            resolved: value.get("resolved") == Some(&Value::Bool(true)),
        }
    }

    pub fn live(&self) -> bool {
        self.state == IN || self.state == ASIDE
    }

    pub fn shown(&self) -> &'static str {
        match (self.state.as_str(), self.put) {
            (IN, _) => "candidate",
            (ASIDE, true) => "putback",
            (ASIDE, false) => "aside",
            (LANDED, _) => "landed",
            (BACK, _) => "back",
            (NEXT, _) => "next",
            _ => "out",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Candidate {
    pub entries: Vec<String>,
    pub tip: Option<String>,
    pub on: String,
    pub verdict: Option<String>,
    pub stage: Option<String>,
    pub by: String,
    pub landed: bool,
    pub at: f64,
}

fn list_of(value: &Value, key: &str) -> Vec<String> {
    value.get(key).and_then(Value::as_array).map_or(vec![], |l| l.iter().filter_map(Value::as_str).map(String::from).collect())
}

impl Candidate {
    fn to_value(&self) -> Value {
        json!({ "entries": self.entries, "tip": opt(self.tip.as_deref()), "on": self.on, "verdict": opt(self.verdict.as_deref()), "stage": opt(self.stage.as_deref()), "by": self.by, "landed": self.landed, "at": num(self.at) })
    }

    fn from_value(value: &Value) -> Candidate {
        Candidate {
            entries: list_of(value, "entries"),
            tip: string(value, "tip").map(String::from),
            on: text(value, "on"),
            verdict: string(value, "verdict").map(String::from),
            stage: string(value, "stage").map(String::from),
            by: text(value, "by"),
            landed: value.get("landed") == Some(&Value::Bool(true)),
            at: value.get("at").and_then(Value::as_f64).unwrap_or(0.0),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Batch {
    pub id: String,
    pub repo: String,
    pub base: String,
    pub run: Option<String>,
    pub state: String,
    pub started_at: f64,
    pub ended_at: Option<f64>,
    pub main: String,
    pub now: String,
    pub worker: String,
    pub branch: String,
    pub attempt: u64,
    pub starts: u64,
    pub size: u32,
    pub halves: bool,
    pub tests: bool,
    pub most: Option<u32>,
    pub settle: Option<String>,
    pub each: Vec<String>,
    pub labels: Value,
    pub members: Vec<Member>,
    pub candidates: Vec<Candidate>,
    pub choice: Option<Vec<String>>,
    pub chains: BTreeMap<String, String>,
    pub landed: Vec<String>,
    pub settling: bool,
    pub pending: bool,
    pub restarting: bool,
    pub done: bool,
    pub over: Option<Result<String, String>>,
    pub recorded: i64,
    pub stage: Option<String>,
    pub label: Option<String>,
    pub needs: Option<String>,
    pub told: Option<String>,
    pub waits: Option<String>,
    pub kept: Value,
}

impl Batch {
    fn to_row(&self) -> BatchRow {
        let over = self.over.as_ref().map_or(Value::Null, |over| match over {
            Ok(head) => json!({ "ok": head }),
            Err(why) => json!({ "why": why }),
        });
        let doc = json!({
            "main": self.main, "now": self.now, "worker": self.worker, "branch": self.branch, "attempt": self.attempt, "starts": self.starts, "size": self.size,
            "halves": self.halves, "tests": self.tests, "most": self.most, "settle": opt(self.settle.as_deref()), "each": self.each, "labels": self.labels,
            "entries": self.members.iter().map(Member::to_value).collect::<Vec<_>>(),
            "candidates": self.candidates.iter().map(Candidate::to_value).collect::<Vec<_>>(),
            "choice": self.choice, "chains": self.chains, "landed": self.landed,
            "settling": self.settling, "pending": self.pending, "restarting": self.restarting, "done": self.done, "over": over, "recorded": self.recorded,
            "stage": opt(self.stage.as_deref()), "label": opt(self.label.as_deref()), "needs": opt(self.needs.as_deref()), "told": opt(self.told.as_deref()), "waits": opt(self.waits.as_deref()),
            "kept": self.kept,
        });
        BatchRow { id: self.id.clone(), repo: self.repo.clone(), base: self.base.clone(), run: self.run.clone(), state: self.state.clone(), started_at: self.started_at, ended_at: self.ended_at, doc }
    }

    pub fn from_row(row: &BatchRow) -> Batch {
        let doc = &row.doc;
        let flag = |key: &str| doc.get(key) == Some(&Value::Bool(true));
        let over = doc.get("over").filter(|o| o.is_object()).map(|o| match string(o, "ok") {
            Some(head) => Ok(head.to_string()),
            None => Err(text(o, "why")),
        });
        Batch {
            id: row.id.clone(),
            repo: row.repo.clone(),
            base: row.base.clone(),
            run: row.run.clone(),
            state: row.state.clone(),
            started_at: row.started_at,
            ended_at: row.ended_at,
            main: text(doc, "main"),
            now: text(doc, "now"),
            worker: text(doc, "worker"),
            branch: text(doc, "branch"),
            attempt: doc.get("attempt").and_then(Value::as_u64).unwrap_or(1),
            starts: doc.get("starts").and_then(Value::as_u64).unwrap_or(0),
            size: doc.get("size").and_then(Value::as_u64).unwrap_or(1) as u32,
            halves: flag("halves"),
            tests: flag("tests"),
            most: doc.get("most").and_then(Value::as_u64).map(|n| n as u32),
            settle: string(doc, "settle").map(String::from),
            each: list_of(doc, "each"),
            labels: doc.get("labels").cloned().unwrap_or(Value::Null),
            members: doc.get("entries").and_then(Value::as_array).map_or(vec![], |l| l.iter().map(Member::from_value).collect()),
            candidates: doc.get("candidates").and_then(Value::as_array).map_or(vec![], |l| l.iter().map(Candidate::from_value).collect()),
            choice: doc.get("choice").filter(|c| c.is_array()).map(|_| list_of(doc, "choice")),
            chains: doc.get("chains").and_then(Value::as_object).map_or_else(BTreeMap::new, |m| m.iter().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect()),
            landed: list_of(doc, "landed"),
            settling: flag("settling"),
            pending: flag("pending"),
            restarting: flag("restarting"),
            done: flag("done"),
            over,
            recorded: doc.get("recorded").and_then(Value::as_i64).unwrap_or(0),
            stage: string(doc, "stage").map(String::from),
            label: string(doc, "label").map(String::from),
            needs: string(doc, "needs").map(String::from),
            told: string(doc, "told").map(String::from),
            waits: string(doc, "waits").map(String::from),
            kept: doc.get("kept").cloned().unwrap_or(Value::Null),
        }
    }

    pub fn member(&self, queue: &str) -> Option<&Member> {
        self.members.iter().find(|m| m.queue == queue)
    }

    fn member_mut(&mut self, queue: &str) -> Option<&mut Member> {
        self.members.iter_mut().find(|m| m.queue == queue)
    }

    pub fn place(&self, queue: &str) -> usize {
        self.members.iter().position(|m| m.queue == queue).map_or(0, |i| i + 1)
    }

    pub fn live(&self) -> Vec<String> {
        self.members.iter().filter(|m| m.live()).map(|m| m.queue.clone()).collect()
    }

    pub fn candidate(&self) -> Vec<String> {
        self.candidates.last().map(|c| c.entries.clone()).unwrap_or_default()
    }

    fn tried(&self, all: bool) -> Vec<Tried> {
        let upto = if all { self.candidates.len() } else { self.candidates.len().saturating_sub(1) };
        self.candidates[..upto].iter().filter(|c| !c.entries.is_empty()).filter_map(|c| Some(Tried { entries: c.entries.clone(), pass: c.verdict.as_deref()? == "pass" })).collect()
    }

    pub fn suspects(&self) -> Vec<String> {
        settle::suspects(&self.tried(true), &self.live())
    }

    fn key(&self, upto: &[String]) -> String {
        self.landed.iter().chain(upto.iter()).cloned().collect::<Vec<_>>().join(",")
    }

    fn names(&self, entries: &[String]) -> String {
        let every: Vec<&Member> = self.members.iter().filter(|m| m.state != OUT).collect();
        match entries.len() {
            0 => "nothing".into(),
            n if n == every.len() => format!("all {n}"),
            1 => format!("the {}", ordinal(self.place(&entries[0]))),
            n if every.len() - n <= 2 && every.iter().filter(|m| !entries.contains(&m.queue)).all(|m| m.live()) => {
                let gone: Vec<String> = every.iter().filter(|m| !entries.contains(&m.queue)).map(|m| format!("the {}", ordinal(self.place(&m.queue)))).collect();
                format!("{n}, without {}", gone.join(" and "))
            }
            n => {
                let places: Vec<usize> = entries.iter().map(|e| self.place(e)).collect();
                let run = places.windows(2).all(|w| w[1] == w[0] + 1);
                match run {
                    true => format!("{n}: the {} to the {}", ordinal(places[0]), ordinal(places[n - 1])),
                    false => format!("{n}: the {}", places.iter().map(|p| ordinal(*p)).collect::<Vec<_>>().join(", ")),
                }
            }
        }
    }

    pub fn doing(&self) -> String {
        let candidate = self.candidate();
        let what = self.label.clone().or_else(|| self.stage.clone()).unwrap_or_else(|| "starting".into());
        format!("{what} {}", self.names(&candidate))
    }
}

pub fn line(row: &QueueRow) -> f64 {
    row.doc.get("line").and_then(Value::as_f64).unwrap_or(row.queued_at)
}

pub fn batch_size(pipeline: &str) -> Option<u32> {
    kanna_pipe::parse(pipeline).ok()?.batch.map(|b| b.size)
}

fn is_ancestor(repo: &Path, a: &str, b: &str) -> bool {
    git(repo, &["merge-base", "--is-ancestor", a, b]).is_ok()
}

fn fill_batch(template: &str, main: &str, base: &str, branch: &str) -> String {
    [("{main}", main), ("{base}", short(base)), ("{queue}", branch)].iter().fold(template.to_string(), |text, (key, value)| text.replace(key, value))
}

fn lines_of(test: &TestRow) -> Vec<String> {
    list_of(&test.doc, "lines")
}

fn tests_at(repo: &Path, main: &str, head: &str) -> Option<Tests> {
    Merging::of(repo, main, head).ok().map(|merging| merging.tests())
}

fn entries_file(batch: &Batch) -> Option<PathBuf> {
    let common = git(Path::new(&batch.repo), &["rev-parse", "--path-format=absolute", "--git-common-dir"]).ok()?;
    Some(Path::new(&common).join(ENTRIES_FOLDER).join(format!("{}.tsv", batch.id)))
}

enum Landing {
    Landed(String),
    Wait(String),
    Moved,
}

impl Queue {
    pub(super) fn open_batches(db: &Db) -> Vec<Batch> {
        db.batches(true, 1000).unwrap_or_default().iter().map(Batch::from_row).collect()
    }

    pub(super) fn batch_of_run(&self, run: &str) -> Option<Batch> {
        self.batches.borrow().iter().find(|b| b.run.as_deref() == Some(run)).cloned()
    }

    pub(super) fn batch_in(&self, repo: &str) -> Option<Batch> {
        self.batches.borrow().iter().find(|b| b.repo == repo).cloned()
    }

    fn batch_by(&self, id: &str) -> Option<Batch> {
        self.batches.borrow().iter().find(|b| b.id == id).cloned()
    }

    fn save_batch(&self, batch: &Batch) {
        if let Err(error) = self.db.put_batch(&batch.to_row()) {
            log!("kanna-daemon: couldn't save {} in kanna.db: {error}", batch.id);
        }
        let mut batches = self.batches.borrow_mut();
        batches.retain(|b| b.id != batch.id);
        if batch.state == "open" {
            batches.push(batch.clone());
        }
        drop(batches);
        if let Some(tasks) = self.tasks.upgrade() {
            tasks.queue_moved();
        }
    }

    fn row_of(&self, queue: &str) -> Option<QueueRow> {
        self.live.borrow().iter().find(|q| q.id == queue).cloned()
    }

    pub(super) fn begin_batch(self: &Rc<Self>, repo: &str, main: &str, base: &str, size: u32) {
        let mut waiting: Vec<QueueRow> = self.live.borrow().iter().filter(|q| q.repo == repo && q.state == "queued").cloned().collect();
        waiting.sort_by(|a, b| line(a).total_cmp(&line(b)));
        let mut taken: Vec<QueueRow> = vec![];
        let mains = tests_at(Path::new(repo), base, base);
        let mut alone = false;
        for row in waiting {
            if row.doc.get("settled") != Some(&Value::Bool(true)) {
                return;
            }
            let solo = row.doc.get("solo") == Some(&Value::Bool(true)) || mains.is_none() || tests_at(Path::new(repo), base, &row.head) != mains;
            if solo && !taken.is_empty() {
                break;
            }
            taken.push(row);
            alone = solo;
            if solo || taken.len() as u32 >= size {
                break;
            }
        }
        if taken.is_empty() {
            return;
        }
        let newest = taken.iter().map(|row| row.queued_at).fold(0.0, f64::max);
        let left = GATHER - (now() - newest);
        if !alone && (taken.len() as u32) < size && left > 0.0 {
            return self.retry.set(Some(Instant::now() + Duration::from_secs_f64(left)));
        }
        let id = match self.db.new_batch_id() {
            Ok(id) => id,
            Err(error) => return log!("kanna-daemon: can't start a batch for {repo}: {error}"),
        };
        let members: Vec<Member> = taken.iter().map(Member::of).collect();
        let entries: Vec<String> = members.iter().map(|m| m.queue.clone()).collect();
        let batch = Batch { id: id.clone(), repo: repo.to_string(), base: base.to_string(), now: base.to_string(), main: main.to_string(), state: "open".into(), started_at: now(), attempt: 1, size, members, candidates: vec![Candidate { entries, on: base.to_string(), by: "start".into(), at: now(), ..Candidate::default() }], ..Batch::default() };
        for mut row in taken {
            row.state = "testing".into();
            patch(&mut row.doc, json!({ "batch": id, "since": now(), "base": base, "main": main, "worker": null, "queueBranch": null, "merge": null, "stage": null, "label": null, "result": null, "answers": null, "resolved": null, "conflicts": null, "logs": null, "logOf": null, "needs": null, "told": null, "asks": null, "waits": null, "batchNote": null }));
            self.save(&row);
        }
        log!("kanna-daemon: {id} takes {} of {repo}'s merge queue on {main} {}", batch.members.len(), short(base));
        self.start_batch(batch);
    }

    fn start_batch(self: &Rc<Self>, mut batch: Batch) {
        let repo = PathBuf::from(&batch.repo);
        batch.starts += 1;
        let branch = if batch.starts == 1 { format!("queue/{}", batch.id) } else { format!("queue/{}-{}", batch.id, batch.starts) };
        let worker = match prepare_worker(&repo, &branch, &batch.now) {
            Ok(worker) => worker,
            Err(error) => return self.fail_batch(batch, &format!("can't get the queue's worktree ready: {error}")),
        };
        (batch.worker, batch.branch) = (worker.clone(), branch.clone());
        let mains = Merging::of(&repo, &batch.now, &batch.now);
        if batch.live().len() > 1 {
            let tests = mains.as_ref().ok().map(Merging::tests);
            let own: Vec<String> = batch.members.iter().filter(|m| m.live() && tests_at(&repo, &batch.now, &m.head) != tests).map(|m| m.queue.clone()).collect();
            for queue in &own {
                log!("kanna-daemon: {queue} leaves {}: it changes what the queue tests with, so it runs alone", batch.id);
                self.to_line(&mut batch, queue, true, None);
            }
            if let Some(last) = batch.candidates.last_mut() {
                last.entries.retain(|q| !own.contains(q));
            }
        }
        let live: Vec<Member> = batch.members.iter().filter(|m| m.live()).cloned().collect();
        let merging = match live.as_slice() {
            [] => return self.finish_batch(batch),
            [only] => Merging::of(&repo, &batch.now, &only.head),
            _ => mains,
        };
        let merging = match merging {
            Ok(merging) => merging,
            Err(error) => {
                let why = format!("can't read the merge queue's pipeline on {}: {error}", self.main_name(&batch));
                return self.fail_batch(batch, &why);
            }
        };
        let Some((pipeline, shown)) = merging.pipeline() else {
            return self.fail_batch(batch, &format!("this repo has no tests for the merge queue any more: set merge.test, or write {PIPELINE_FILE}"));
        };
        if let Ok(parsed) = kanna_pipe::parse(&pipeline) {
            batch.settle = parsed.settle().map(|s| s.name.clone());
            batch.halves = parsed.settle().is_some_and(|s| matches!(s.kind, kanna_pipe::Kind::Settle { halves: true }));
            batch.each = parsed.stages.iter().filter(|s| s.each_entry).map(|s| s.name.clone()).collect();
            batch.most = batch.settle.as_ref().and_then(|settle| parsed.arrows.iter().find(|a| a.from == *settle && a.when == Some(kanna_pipe::Verdict::Fail))).and_then(|a| a.max).map(|n| n + 1);
            batch.tests = parsed.stages.iter().any(|s| !s.each_entry && matches!(s.kind, kanna_pipe::Kind::Run { .. } | kanna_pipe::Kind::Agent(_)));
        }
        batch.labels = labels(&pipeline);
        (batch.settling, batch.pending, batch.done, batch.over, batch.recorded, batch.choice) = (false, false, false, None, 0, None);
        (batch.stage, batch.label, batch.needs, batch.told, batch.waits) = (None, None, None, None, None);
        let mut prompts = merging.prompts();
        prompts.entry(RESOLVE_PROMPT.to_string()).or_insert_with(|| fill_batch(BATCH_RESOLVE_TEXT, &batch.main, &batch.now, &branch));
        prompts.entry(PROMPT.to_string()).or_insert_with(|| fill_batch(BATCH_JUDGE_TEXT, &batch.main, &batch.now, &branch));
        let candidate = batch.candidate();
        self.set_up(&batch, &candidate);
        let mut env = BTreeMap::from([(BASE_VAR.to_string(), batch.now.clone()), (BATCH_VAR.to_string(), batch.id.clone())]);
        if let Some(file) = entries_file(&batch) {
            env.insert(ENTRIES_VAR.to_string(), file.to_string_lossy().into_owned());
        }
        if let Some(command) = merging.merge_test() {
            env.insert(TEST_VAR.to_string(), command);
        }
        self.write_entries(&batch);
        let live: Vec<&Member> = batch.members.iter().filter(|m| m.live()).collect();
        let request = format!("Merge {} into {} {}:\n\n{}", if live.len() == 1 { "a branch".to_string() } else { format!("{} branches", live.len()) }, batch.main, short(&batch.now), live.iter().map(|m| format!("- {}", m.message)).collect::<Vec<_>>().join("\n"));
        let Some(runs) = self.runs.upgrade() else { return };
        let first = live.first().map(|m| m.task.clone()).unwrap_or_default();
        let started = Started { task: first, repo: batch.repo.clone(), worker, branch, base: batch.now.clone(), text: pipeline, shown, name: PIPELINE.into(), request, prompts, owner: Some(runs::QUEUE.into()), env, by: batch.id.clone(), agent: false };
        self.save_batch(&batch);
        match runs.start_owned(started) {
            Ok(run) => {
                log!("kanna-daemon: {} tests {} on {} {} as {run}", batch.id, batch.names(&candidate), batch.main, short(&batch.now));
                batch.run = Some(run);
                self.save_batch(&batch);
                self.sync_rows(&batch);
            }
            Err(error) => self.fail_batch(batch, &format!("its pipeline can't run: {}", error.message)),
        }
    }

    fn fail_batch(self: &Rc<Self>, mut batch: Batch, why: &str) {
        for queue in batch.live() {
            self.fail(&queue, why, vec![]);
            if let Some(member) = batch.member_mut(&queue) {
                member.state = BACK.into();
            }
        }
        self.finish_batch(batch);
    }

    fn finish_batch(&self, mut batch: Batch) {
        let worker = Path::new(&batch.worker);
        if !batch.worker.is_empty() && worker.is_dir() {
            let _ = git(worker, &["merge", "--abort"]);
            match git(worker, &["checkout", "-q", "-f", "--detach"]) {
                Ok(_) => {
                    for n in 1..=batch.starts {
                        let branch = if n == 1 { format!("queue/{}", batch.id) } else { format!("queue/{}-{n}", batch.id) };
                        let _ = git(Path::new(&batch.repo), &["branch", "-D", &branch]);
                    }
                }
                Err(error) => log!("kanna-daemon: {}'s worktree {} stays on its branch: {error}", batch.id, batch.worker),
            }
        }
        if let Some(file) = entries_file(&batch) {
            let _ = fs::remove_file(file);
        }
        batch.state = "ended".into();
        batch.ended_at = Some(now());
        (batch.settling, batch.pending, batch.restarting) = (false, false, false);
        log!("kanna-daemon: {} is over: {} landed, {} handed back, {} back in line", batch.id, batch.members.iter().filter(|m| m.state == LANDED).count(), batch.members.iter().filter(|m| m.state == BACK).count(), batch.members.iter().filter(|m| m.state == NEXT).count());
        self.save_batch(&batch);
        self.soon.set(true);
    }

    fn set_up(&self, batch: &Batch, entries: &[String]) {
        let worker = Path::new(&batch.worker);
        let known = (1..=entries.len()).rev().find_map(|k| batch.chains.get(&batch.key(&entries[..k])).cloned());
        let to = known.unwrap_or_else(|| batch.now.clone());
        let _ = git(worker, &["merge", "--abort"]);
        if let Err(error) = git(worker, &["reset", "-q", "--hard", &to]) {
            log!("kanna-daemon: {} can't set its worktree to {to}: {error}", batch.id);
        }
        let _ = git(worker, &["clean", "-fdq"]);
    }

    fn write_entries(&self, batch: &Batch) {
        let Some(file) = entries_file(batch) else { return };
        let lines: Vec<String> = batch.members.iter().map(|m| format!("{}\t{}\t{}\t{}\t{}\n", m.task, m.branch, m.head, m.merge.as_deref().unwrap_or("-"), m.shown())).collect();
        if let Some(dir) = file.parent() {
            let _ = fs::create_dir_all(dir);
        }
        if let Err(error) = fs::write(&file, lines.concat()) {
            log!("kanna-daemon: can't write {}'s entries to {}: {error}", batch.id, file.display());
        }
    }

    fn sync_rows(&self, batch: &Batch) {
        let of = batch.members.len();
        let suspects = batch.suspects();
        for (index, member) in batch.members.iter().enumerate() {
            let Some(mut row) = self.row_of(&member.queue).filter(|r| r.state == "testing") else { continue };
            let before = row.clone();
            row.run = batch.run.clone();
            let shows = member.state == IN;
            patch(&mut row.doc, json!({
                "batch": batch.id, "place": index + 1, "of": of, "in": member.shown(), "suspect": suspects.contains(&member.queue), "suspects": suspects.len(),
                "stage": opt(batch.stage.as_deref().filter(|_| shows)), "label": opt(batch.label.as_deref().filter(|_| shows)), "labels": batch.labels,
                "needs": opt(batch.needs.as_deref().filter(|_| shows)), "told": opt(batch.told.as_deref().filter(|_| shows)),
                "merge": opt(member.merge.as_deref()), "put": opt(member.why.as_deref().filter(|_| member.put)), "base": batch.base, "main": batch.main,
                "kept": batch.kept.get("kept").cloned().unwrap_or(Value::Null), "sections": batch.kept.get("sections").cloned().unwrap_or(Value::Null),
            }));
            if row != before {
                self.save(&row);
            }
        }
    }

    pub(super) fn batch_entries(&self, run: &str) -> Vec<Entered> {
        let Some(batch) = self.batch_of_run(run) else { return vec![] };
        let candidate = batch.candidate();
        let count = batch.members.iter().filter(|m| m.state != OUT).count();
        candidate
            .iter()
            .filter_map(|queue| batch.member(queue).filter(|m| m.state == IN))
            .map(|m| {
                let ahead = candidate.iter().position(|q| *q == m.queue).unwrap_or(0) + batch.landed.len();
                let onto = match ahead {
                    0 => format!("{} {}", batch.main, short(&batch.base)),
                    1 => format!("{} {} and the entry merged before it", batch.main, short(&batch.base)),
                    n => format!("{} {} and the {n} entries merged before it", batch.main, short(&batch.base)),
                };
                let text = format!("The entry: \"{}\", branch `{}` at {} (in `$KANNA_MERGE_HEAD`), the {} of {count} in this batch. It merges onto {onto}; the worktree is there now. Its merge message is in `$KANNA_MERGE_MESSAGE`.", m.name, m.branch, short(&m.head), ordinal(batch.place(&m.queue)));
                let env = BTreeMap::from([(HEAD_VAR.to_string(), m.head.clone()), (MESSAGE_VAR.to_string(), m.message.clone()), (TASK_VAR.to_string(), m.task.clone()), (BRANCH_VAR.to_string(), m.branch.clone()), (NAME_VAR.to_string(), m.name.clone())]);
                Entered { id: m.queue.clone(), name: m.branch.clone(), head: m.head.clone(), text, env }
            })
            .collect()
    }

    pub(super) fn entry_left(self: &Rc<Self>, run: &str, queue: &str, stage: &str, ended: &Ended) {
        let Some(mut batch) = self.batch_of_run(run) else { return };
        let Some(member) = batch.member(queue).cloned() else { return };
        let repo = PathBuf::from(&batch.repo);
        let worker = PathBuf::from(&batch.worker);
        let under = git(&worker, &["rev-parse", "--verify", "HEAD"]).unwrap_or_default();
        let with_main = crate::task_events::conflicts(&repo, &batch.now, &member.head).unwrap_or_default();
        let with_batch = if with_main.is_empty() && !under.is_empty() { crate::task_events::conflicts(&repo, &under, &member.head).unwrap_or_default() } else { vec![] };
        let shown = batch.labels.get(stage).and_then(Value::as_str).unwrap_or(stage).to_string();
        if let Some(last) = batch.candidates.last_mut() {
            last.entries.retain(|q| q != queue);
        }
        if with_main.is_empty() && !with_batch.is_empty() {
            let ahead = batch.members.iter().filter(|m| m.state == IN && m.queue != queue).find(|m| !crate::task_events::conflicts(&repo, &m.head, &member.head).unwrap_or_default().is_empty()).map(|m| m.name.clone());
            let waits = match &ahead {
                Some(ahead) => format!("conflicts with \u{201C}{ahead}\u{201D} in the batch before it: it merges once that has landed"),
                None => "conflicts with an entry of the batch before it: it merges once that has landed".to_string(),
            };
            log!("kanna-daemon: {queue} leaves {} at {shown}: it {waits}", batch.id);
            self.to_line(&mut batch, queue, false, Some(&waits));
            self.save_batch(&batch);
            self.write_entries(&batch);
            return self.sync_rows(&batch);
        }
        let answer = ended.answer.trim().to_string();
        let agent = !answer.is_empty();
        let lines: Vec<String> = if agent { vec![] } else { ended.feedback.lines().map(String::from).collect() };
        let why = match (agent, with_main.is_empty()) {
            (true, _) => answer.lines().next().unwrap_or("").trim().to_string(),
            (false, false) => format!("it conflicts with {} in {}", batch.main, with_main.join(", ")),
            (false, true) => format!("{shown} failed"),
        };
        if let Some(mut row) = self.row_of(queue) {
            let result = if agent { json!({ "verdict": "fail", "note": answer, "stage": stage, "label": opt(batch.labels.get(stage).and_then(Value::as_str)) }) } else { Value::Null };
            patch(&mut row.doc, json!({ "conflicts": with_main, "result": result, "base": batch.now, "needs": null, "told": null, "label": null, "in": BACK, "batchNote": " Your branch is as you left it." }));
            self.save(&row);
        }
        if let Some(member) = batch.member_mut(queue) {
            member.state = BACK.into();
            member.why = Some(why.clone());
        }
        self.save_batch(&batch);
        self.write_entries(&batch);
        self.fail(queue, &why, lines);
        self.sync_rows(&batch);
    }

    fn to_line(&self, batch: &mut Batch, queue: &str, solo: bool, waits: Option<&str>) {
        let place = batch.place(queue);
        if let Some(member) = batch.member_mut(queue) {
            member.state = NEXT.into();
        }
        let Some(mut row) = self.row_of(queue) else { return };
        row.state = "queued".into();
        row.run = None;
        let attempt = row.doc.get("attempt").and_then(Value::as_u64).unwrap_or(1);
        patch(&mut row.doc, json!({ "batch": null, "was": batch.id, "place": null, "of": null, "in": null, "suspect": null, "suspects": null, "stage": null, "label": null, "needs": null, "told": null, "put": null, "merge": null, "settled": true, "solo": solo, "waits": opt(waits), "line": num(batch.started_at - 2.0e9 + place as f64 * 1.0e-3), "attempt": attempt + 1 }));
        self.save(&row);
    }

    pub(super) fn base_untested(&self, run: &str, stage: &str) -> Option<String> {
        let batch = self.batch_of_run(run)?;
        let known = self.db.tests_of(&batch.repo, &batch.now).unwrap_or_default().iter().any(|t| t.stage == stage);
        (!known).then(|| batch.now.clone())
    }

    pub(super) fn ask_settle(&self, run: &str) {
        let Some(mut batch) = self.batch_of_run(run) else { return };
        batch.settling = true;
        self.save_batch(&batch);
        self.soon.set(true);
    }

    fn kept_dir(&self, repo: &str) -> Option<PathBuf> {
        let common = git(Path::new(repo), &["rev-parse", "--path-format=absolute", "--git-common-dir"]).ok()?;
        let dir = Path::new(&common).join("kanna/merge-queue/tests");
        fs::create_dir_all(&dir).ok()?;
        Some(dir)
    }

    fn record_tests(&self, batch: &mut Batch) -> bool {
        let Some(run) = batch.run.clone() else { return false };
        let mut found = false;
        let after = batch.recorded;
        for stage in self.db.stages(&run).unwrap_or_default().iter().filter(|s| s.id > after) {
            if stage.ended_at.is_none() {
                break;
            }
            batch.recorded = stage.id;
            found = true;
            let verdict = stage.verdict.as_deref().unwrap_or("");
            let tested = text(&stage.doc, "start");
            if stage.kind != "run" || batch.each.contains(&stage.stage) || !matches!(verdict, "pass" | "fail") || tested.is_empty() {
                continue;
            }
            let kept = string(&stage.doc, "log").and_then(|from| {
                let dir = self.kept_dir(&batch.repo)?;
                let to = dir.join(format!("{}-{}-{}.log", short(&tested), stage.stage, stage.id));
                copy_readable(from, &to).ok()?;
                let mut logs: Vec<(SystemTime, PathBuf)> = fs::read_dir(&dir).into_iter().flatten().flatten().filter_map(|f| Some((f.metadata().ok()?.modified().ok()?, f.path()))).collect();
                logs.sort_by(|a, b| b.0.cmp(&a.0));
                for (_, old) in logs.into_iter().skip(KEPT_TESTS) {
                    let _ = fs::remove_file(old);
                }
                Some(to.to_string_lossy().into_owned())
            });
            let lines: Vec<String> = list_of(&stage.doc, "failures");
            let row = TestRow { id: 0, repo: batch.repo.clone(), tested: tested.clone(), stage: stage.stage.clone(), verdict: verdict.to_string(), at: stage.ended_at.unwrap_or_else(now), doc: json!({ "lines": lines, "log": opt(kept.as_deref()), "batch": batch.id, "run": run, "main": stage.instance.as_deref() == Some(BASE) }) };
            if let Err(error) = self.db.add_test(&row) {
                log!("kanna-daemon: couldn't record {}'s {} at {tested}: {error}", batch.id, stage.stage);
            }
        }
        found
    }

    fn note_chain(&self, batch: &mut Batch) -> bool {
        let worker = PathBuf::from(&batch.worker);
        let Some(candidate) = batch.candidates.last().filter(|c| c.tip.is_none()).cloned() else { return false };
        let Ok(head) = git(&worker, &["rev-parse", "--verify", "HEAD"]) else { return false };
        let firsts: Vec<String> = git(&worker, &["rev-list", "--first-parent", "--reverse", &format!("{}..{head}", batch.now)]).unwrap_or_default().lines().map(String::from).collect();
        let (mut at, mut upto) = (0, vec![]);
        for queue in &candidate.entries {
            let Some(member) = batch.member(queue).cloned() else { continue };
            let Some(index) = firsts[at..].iter().position(|c| is_ancestor(&worker, &member.head, c)) else { return false };
            at += index + 1;
            let commit = firsts[at - 1].clone();
            upto.push(queue.clone());
            batch.chains.insert(batch.key(&upto), commit.clone());
            let resolved = git(&worker, &["rev-list", "--parents", "-n", "1", &commit]).ok().and_then(|parents| parents.split_whitespace().nth(1).map(String::from)).is_some_and(|under| !crate::task_events::conflicts(&worker, &under, &member.head).unwrap_or_default().is_empty());
            if let Some(member) = batch.member_mut(queue) {
                member.merge = Some(commit);
                member.resolved = resolved;
            }
        }
        if let Some(last) = batch.candidates.last_mut() {
            last.tip = Some(head);
        }
        self.write_entries(batch);
        true
    }

    fn write_batch_output(&self, batch: &mut Batch) -> bool {
        let mut row = QueueRow { id: batch.id.clone(), repo: batch.repo.clone(), task: String::new(), head: String::new(), state: "testing".into(), queued_at: batch.started_at, ended_at: None, run: batch.run.clone(), doc: json!({ "labels": batch.labels, "name": batch.id }) };
        if let Some(kept) = batch.kept.as_object() {
            for (key, value) in kept {
                row.doc[key.as_str()] = value.clone();
            }
        }
        if !self.write_output(&mut row) {
            return false;
        }
        batch.kept = json!({ "kept": row.doc.get("kept"), "sections": row.doc.get("sections"), "outputOf": row.doc.get("outputOf") });
        true
    }

    pub(super) fn batch_moved(&self, run: &str) {
        let Ok(batches) = self.batches.try_borrow() else { return };
        let Some(mut batch) = batches.iter().find(|b| b.run.as_deref() == Some(run)).cloned() else { return };
        drop(batches);
        if self.live.try_borrow().is_err() || batch.restarting {
            return;
        }
        let before = batch.clone();
        let Some(place) = self.runs.upgrade().and_then(|runs| runs.place_of(run)) else { return };
        let recorded = self.record_tests(&mut batch);
        let stage = place.stage.clone().or_else(|| batch.stage.clone());
        if stage.as_deref().is_some_and(|s| !batch.each.contains(&s.to_string())) {
            self.note_chain(&mut batch);
        }
        let needs = place.why.filter(|_| matches!(place.state.as_str(), "paused" | "waiting"));
        let label = match (stage.as_deref(), place.instance.as_deref()) {
            (Some(stage), Some(BASE)) if !batch.each.contains(&stage.to_string()) => Some(format!("{} {}", batch.labels.get(stage).and_then(Value::as_str).unwrap_or(stage), batch.main)),
            (Some(stage), _) => batch.labels.get(stage).and_then(Value::as_str).map(String::from),
            _ => None,
        };
        if stage.as_deref() != batch.settle.as_deref() {
            batch.pending = false;
        }
        batch.told = needs.as_ref().and_then(|_| batch.told.clone());
        (batch.stage, batch.label, batch.needs) = (stage, label, needs);
        if recorded || batch.stage != before.stage {
            self.write_batch_output(&mut batch);
        }
        if batch != before {
            self.save_batch(&batch);
            self.sync_rows(&batch);
        }
    }

    pub(super) fn batch_tells(&self, run: &str, said: &str) {
        let Some(mut batch) = self.batch_of_run(run) else { return };
        let why = self.runs.upgrade().and_then(|runs| runs.place_of(run)).and_then(|p| p.why).unwrap_or_else(|| said.lines().next().unwrap_or("").to_string());
        log!("kanna-daemon: {} waits for you: {why}", batch.id);
        (batch.needs, batch.told) = (Some(why.clone()), Some(said.to_string()));
        self.write_batch_output(&mut batch);
        self.save_batch(&batch);
        self.sync_rows(&batch);
        let Some(first) = batch.members.iter().find(|m| m.state == IN).cloned() else { return };
        let name = if batch.live().len() == 1 { first.name.clone() } else { format!("A batch of {}", batch.live().len()) };
        if let Some(mut row) = self.row_of(&first.queue) {
            self.keep_asks(&mut row, said);
            self.save(&row);
        }
        if let Some(tasks) = self.tasks.upgrade() {
            tasks.queue_needs(&first.task, &first.queue, &needs_you(&name, &tasks.short_of(&first.task), said));
        }
        if let Some(on_needs) = self.on_needs.borrow().as_ref() {
            on_needs(&first.queue, &format!("\u{201C}{name}\u{201D} waits in the merge queue"), &why);
        }
    }

    pub(super) fn step_batch(self: &Rc<Self>, batch: &Batch) {
        if batch.over.is_some() {
            return self.conclude(batch.clone());
        }
        if batch.settling {
            return self.settle_batch(batch.clone());
        }
        let Some(run) = batch.run.clone() else { return self.start_batch(batch.clone()) };
        let found = self.db.runs(Some(&batch.repo)).ok().and_then(|r| r.into_iter().find(|r| r.id == run));
        match found {
            Some(r) if runs::LIVE.contains(&r.state.as_str()) => {}
            Some(r) if r.state == "done" => {
                let head = git(Path::new(&batch.repo), &["rev-parse", "--verify", &format!("refs/heads/{}", r.branch)]);
                self.batch_ended(&run, head);
            }
            Some(r) => self.batch_ended(&run, Err(string(&r.doc, "why").unwrap_or("the run stopped").to_string())),
            None => self.restart_batch(batch.clone(), "its run is gone", false),
        }
    }

    fn verdict_of(&self, batch: &Batch) -> Result<Option<(StageRow, bool)>, String> {
        let Some(run) = batch.run.as_deref() else { return Ok(None) };
        let stages = self.db.stages(run).map_err(|e| e.to_string())?;
        let from = stages.iter().rposition(|s| s.kind == "settle" && s.ended_at.is_some()).map_or(0, |i| i + 1);
        let found = stages[from..].iter().rev().find(|s| matches!(s.kind.as_str(), "run" | "agent") && !batch.each.contains(&s.stage) && s.instance.as_deref() != Some(BASE) && matches!(s.verdict.as_deref(), Some("pass" | "fail")));
        Ok(found.map(|found| (found.clone(), found.verdict.as_deref() == Some("pass"))))
    }

    fn unread(&self, batch: &Batch, error: &str) {
        log!("kanna-daemon: {} can't read its run's stages, so nothing lands yet: {error}", batch.id);
        self.retry.set(Some(Instant::now() + RETRY));
    }

    fn tested_at_tip(batch: &Batch, stage: &StageRow) -> bool {
        let tip = batch.candidates.last().and_then(|c| c.tip.as_deref());
        tip.is_some() && string(&stage.doc, "start") == tip
    }

    fn land_tip(&self, batch: &Batch, tip: &str) -> Landing {
        let repo = PathBuf::from(&batch.repo);
        let Some(main) = main_branch(&repo) else { return Landing::Wait("the main checkout has no branch checked out".into()) };
        let now_main = git(&repo, &["rev-parse", "--verify", &main]).unwrap_or_default();
        if now_main == tip || is_ancestor(&repo, tip, &now_main) {
            return Landing::Landed(now_main);
        }
        if now_main != batch.now {
            return Landing::Moved;
        }
        match git(&repo, &["merge", "--ff-only", tip]) {
            Ok(_) => Landing::Landed(git(&repo, &["rev-parse", "--verify", &main]).unwrap_or_else(|_| tip.to_string())),
            Err(error) => {
                let files: Vec<&str> = error.lines().filter(|l| l.starts_with('\t')).map(str::trim).collect();
                Landing::Wait(match files.is_empty() {
                    true => format!("the main checkout can't fast-forward: {}", error.lines().next().unwrap_or("")),
                    false => format!("the main checkout has local changes to {}", files.join(", ")),
                })
            }
        }
    }

    fn land_candidate(self: &Rc<Self>, batch: &mut Batch) -> Option<bool> {
        let candidate = batch.candidates.last().cloned()?;
        if candidate.landed || candidate.entries.is_empty() {
            return Some(true);
        }
        let tip = candidate.tip.clone()?;
        match self.land_tip(batch, &tip) {
            Landing::Landed(at) => {
                let count = candidate.entries.len();
                for queue in &candidate.entries {
                    let Some(member) = batch.member_mut(queue) else { continue };
                    member.state = LANDED.into();
                    let (merge, resolved) = (member.merge.clone(), member.resolved);
                    if let Some(mut row) = self.row_of(queue) {
                        patch(&mut row.doc, json!({ "tested": tip, "merge": opt(merge.as_deref()), "resolved": resolved, "result": null, "in": LANDED, "landedWith": count, "needs": null, "told": null, "label": null }));
                        self.save(&row);
                        self.landed(&mut row, &batch.main, merge.as_deref().unwrap_or(&at));
                    }
                }
                batch.landed.extend(candidate.entries.iter().cloned());
                batch.now = tip.clone();
                batch.waits = None;
                if let Some(last) = batch.candidates.last_mut() {
                    last.landed = true;
                }
                log!("kanna-daemon: {} landed {}: {} is at {at}", batch.id, batch.names(&candidate.entries), batch.main);
                Some(true)
            }
            Landing::Wait(why) => {
                if batch.waits.as_deref() != Some(why.as_str()) {
                    log!("kanna-daemon: {} waits to land: {why}", batch.id);
                }
                batch.waits = Some(why);
                self.save_batch(batch);
                self.retry.set(Some(Instant::now() + RETRY));
                None
            }
            Landing::Moved => Some(false),
        }
    }

    fn settle_batch(self: &Rc<Self>, mut batch: Batch) {
        let Some(runs) = self.runs.upgrade() else { return };
        let Some(run) = batch.run.clone() else { return };
        if !runs.settling(&run) {
            batch.settling = false;
            return self.save_batch(&batch);
        }
        if batch.pending {
            batch.settling = false;
            self.save_batch(&batch);
            return runs.settled(&run, false, &format!("next: {}", batch.names(&batch.candidate())));
        }
        self.record_tests(&mut batch);
        self.note_chain(&mut batch);
        let candidate = batch.candidate();
        let known = batch.candidates.last().and_then(|c| c.verdict.clone());
        let verdict = match (candidate.is_empty(), known) {
            (true, _) => None,
            (false, Some(known)) => Some(known == "pass"),
            (false, None) => {
                let found = match self.verdict_of(&batch) {
                    Ok(found) => found,
                    Err(error) => return self.unread(&batch, &error),
                };
                if found.as_ref().is_some_and(|(stage, pass)| *pass && !Queue::tested_at_tip(&batch, stage)) {
                    return self.restart_batch(batch, "the commit its tests passed on isn't its candidate's tip", true);
                }
                let pass = found.as_ref().is_some_and(|(_, pass)| *pass);
                if let Some(last) = batch.candidates.last_mut() {
                    last.verdict = Some(if pass { "pass" } else { "fail" }.into());
                    last.stage = found.map(|(stage, _)| stage.stage);
                }
                self.save_batch(&batch);
                Some(pass)
            }
        };
        if verdict == Some(true) {
            match self.land_candidate(&mut batch) {
                Some(true) => self.save_batch(&batch),
                Some(false) => {
                    let why = format!("{} moved under it", self.main_name(&batch));
                    return self.restart_batch(batch, &why, true);
                }
                None => return,
            }
        }
        let live_before: Vec<String> = batch.members.iter().filter(|m| m.live() || (verdict == Some(true) && candidate.contains(&m.queue))).map(|m| m.queue.clone()).collect();
        let decision = settle::decide(&live_before, &candidate, verdict, &batch.tried(false), batch.choice.as_deref(), batch.halves);
        batch.settling = false;
        batch.choice = None;
        match decision.outcome {
            Outcome::Next { entries, by } => {
                for member in batch.members.iter_mut().filter(|m| m.live()) {
                    let chosen = entries.contains(&member.queue);
                    member.state = if chosen { IN } else { ASIDE }.into();
                    if chosen {
                        member.put = false;
                    }
                }
                let note = format!("next: {}", batch.names(&entries));
                log!("kanna-daemon: {} isn't settled ({} suspects): {note}, {}", batch.id, decision.suspects.len(), if by == settle::JUDGE { "as its judge chose" } else { "by halves" });
                self.set_up(&batch, &entries);
                batch.candidates.push(Candidate { entries, on: batch.now.clone(), by: by.into(), at: now(), ..Candidate::default() });
                batch.pending = true;
                self.write_entries(&batch);
                self.save_batch(&batch);
                self.sync_rows(&batch);
                if let Some(home) = batch.members.iter().find(|m| m.state == IN) {
                    runs.rehome(&run, &home.task);
                }
                runs.settled(&run, false, &note);
            }
            Outcome::Settled { back, solo, line } => {
                if let Some(back) = &back {
                    self.hand_back(&mut batch, back);
                }
                for queue in line.iter().chain(solo.iter()) {
                    self.to_line(&mut batch, queue, solo.contains(queue), None);
                }
                batch.done = true;
                self.save_batch(&batch);
                self.sync_rows(&batch);
                let note = match &back {
                    Some(back) => format!("settled: {} landed, \u{201C}{}\u{201D} is handed back", batch.landed.len(), batch.member(back).map_or("", |m| m.name.as_str())),
                    None => format!("settled: {} landed", batch.landed.len()),
                };
                runs.settled(&run, true, &note);
                if self.batch_by(&batch.id).is_some_and(|b| b.state == "open") && !self.run_live(&run) {
                    self.finish_batch(batch);
                }
            }
        }
    }

    fn run_live(&self, run: &str) -> bool {
        self.runs.upgrade().and_then(|runs| runs.place_of(run)).is_some_and(|p| runs::LIVE.contains(&p.state.as_str()))
    }

    fn main_name(&self, batch: &Batch) -> String {
        if batch.main.is_empty() { "main".to_string() } else { batch.main.clone() }
    }

    fn hand_back(self: &Rc<Self>, batch: &mut Batch, queue: &str) {
        let Some(member) = batch.member(queue).cloned() else { return };
        let main = self.main_name(batch);
        let with = batch.candidates.iter().filter(|c| c.verdict.as_deref() == Some("fail") && c.entries.contains(&member.queue)).min_by_key(|c| c.entries.len()).cloned();
        let without = batch.candidates.iter().rev().find(|c| c.landed && !c.entries.contains(&member.queue)).cloned();
        let test = with.as_ref().and_then(|c| c.tip.clone()).and_then(|tip| self.db.tests_of(&batch.repo, &tip).ok()).and_then(|tests| tests.into_iter().rev().find(|t| t.verdict == "fail"));
        let judged = batch.run.as_deref().and_then(|run| self.db.stages(run).ok()).and_then(|stages| stages.into_iter().rev().find(|s| s.kind == "agent" && !batch.each.contains(&s.stage) && s.verdict.as_deref() == Some("fail")));
        let answer = judged.as_ref().map(|s| text(&s.doc, "answer").trim().to_string()).filter(|a| !a.is_empty());
        let why = member.why.clone().or_else(|| answer.as_ref().and_then(|a| a.lines().next().map(|l| l.trim().to_string()))).filter(|w| !w.is_empty()).unwrap_or_else(|| "the batch's tests fail with it and pass without it".to_string());
        let count = batch.members.iter().filter(|m| m.state != OUT).count();
        let mut note = match count {
            1 => String::new(),
            _ => format!(" It was the {} of {count} in a batch.", ordinal(batch.place(queue))),
        };
        if let Some(with) = with.as_ref().filter(|_| count > 1) {
            note.push_str(&format!(" The tests failed on {} ({})", batch.names(&with.entries), short(with.tip.as_deref().unwrap_or(""))));
            match &without {
                Some(without) => note.push_str(&format!(" and passed on {} without it ({}), which landed.", batch.names(&without.entries), short(without.tip.as_deref().unwrap_or("")))),
                None => note.push('.'),
            }
        }
        note.push_str(" Your branch is as you left it.");
        let lines = test.as_ref().map(lines_of).unwrap_or_default();
        if let Some(mut row) = self.row_of(queue) {
            if let (Some(test), Some(log)) = (&test, test.as_ref().and_then(|t| string(&t.doc, "log"))) {
                self.keep_log(&mut row, &test.stage, log);
                patch(&mut row.doc, json!({ "logOf": test.stage }));
            }
            let result = match (&judged, &answer) {
                (Some(stage), Some(answer)) => json!({ "verdict": "fail", "note": answer, "stage": stage.stage, "label": opt(batch.labels.get(&stage.stage).and_then(Value::as_str)) }),
                _ => Value::Null,
            };
            patch(&mut row.doc, json!({ "base": with.as_ref().map_or(batch.base.clone(), |c| c.on.clone()), "merge": opt(member.merge.as_deref()), "result": result, "batchNote": note, "in": BACK, "needs": null, "told": null, "label": null }));
            self.save(&row);
        }
        if let Some(member) = batch.member_mut(queue) {
            member.state = BACK.into();
            member.why = Some(why.clone());
        }
        log!("kanna-daemon: {} hands {queue} back: {why}", batch.id);
        let _ = main;
        self.fail(queue, &why, lines);
    }

    pub(super) fn batch_ended(self: &Rc<Self>, run: &str, outcome: Result<String, String>) {
        let Some(mut batch) = self.batch_of_run(run) else { return };
        if batch.restarting {
            return;
        }
        self.record_tests(&mut batch);
        self.note_chain(&mut batch);
        self.write_batch_output(&mut batch);
        (batch.needs, batch.told, batch.label) = (None, None, None);
        if batch.done {
            self.sync_rows(&batch);
            return self.finish_batch(batch);
        }
        batch.over = Some(outcome);
        self.save_batch(&batch);
        self.conclude(batch);
    }

    fn conclude(self: &Rc<Self>, mut batch: Batch) {
        let ok = matches!(batch.over, Some(Ok(_)));
        let found = match self.verdict_of(&batch) {
            Ok(found) => found,
            Err(error) => return self.unread(&batch, &error),
        };
        let verdict = match &found {
            Some((stage, true)) if !Queue::tested_at_tip(&batch, stage) && ok && batch.settle.is_none() => {
                batch.over = None;
                return self.restart_batch(batch, "the commit its tests passed on isn't its candidate's tip", true);
            }
            Some((_, pass)) => *pass,
            None => !batch.tests,
        };
        let passed = ok && batch.settle.is_none() && verdict;
        if passed {
            if let Some(last) = batch.candidates.last_mut() {
                last.verdict = Some("pass".into());
                last.stage = found.as_ref().map(|(stage, _)| stage.stage.clone());
            }
            match self.land_candidate(&mut batch) {
                Some(true) => {}
                Some(false) => {
                    batch.over = None;
                    return self.restart_batch(batch, "main moved under it", true);
                }
                None => return,
            }
            for queue in batch.live() {
                self.to_line(&mut batch, &queue, false, None);
            }
            return self.finish_batch(batch);
        }
        let live = batch.live();
        if let [only] = live.as_slice() {
            let (why, lines) = self.failure_of(&mut batch, only, found.map(|(stage, _)| stage));
            if let Some(member) = batch.member_mut(only) {
                member.state = BACK.into();
                member.why = Some(why.clone());
            }
            self.save_batch(&batch);
            self.fail(only, &why, lines);
            return self.finish_batch(batch);
        }
        log!("kanna-daemon: {} ended unsettled, so its {} entries run one at a time", batch.id, live.len());
        for queue in live {
            self.to_line(&mut batch, &queue, true, None);
        }
        self.finish_batch(batch);
    }

    fn failure_of(&self, batch: &mut Batch, queue: &str, last: Option<StageRow>) -> (String, Vec<String>) {
        let stage = last.as_ref().map_or("its pipeline".to_string(), |s| batch.labels.get(&s.stage).and_then(Value::as_str).unwrap_or(&s.stage).to_string());
        let doc = last.as_ref().map_or(Value::Null, |s| s.doc.clone());
        let lines: Vec<String> = string(&doc, "feedback").unwrap_or("").lines().map(String::from).collect();
        let failed = last.as_ref().is_some_and(|s| s.verdict.as_deref() == Some("fail"));
        let answer = last.as_ref().filter(|s| failed && s.kind == "agent").map(|s| text(&s.doc, "answer").trim().to_string()).filter(|a| !a.is_empty());
        let member = batch.member(queue).cloned();
        if let Some(mut row) = self.row_of(queue) {
            if let Some(log) = last.as_ref().and_then(|_| self.db.tests_of(&batch.repo, batch.candidates.last().and_then(|c| c.tip.as_deref()).unwrap_or("")).ok()).and_then(|tests| tests.into_iter().rev().find(|t| t.verdict == "fail")) {
                if let Some(path) = string(&log.doc, "log") {
                    self.keep_log(&mut row, &log.stage, path);
                    patch(&mut row.doc, json!({ "logOf": log.stage }));
                }
            }
            let result = match (&last, &answer) {
                (Some(stage), Some(answer)) => json!({ "verdict": "fail", "note": answer, "stage": stage.stage, "label": opt(batch.labels.get(&stage.stage).and_then(Value::as_str)) }),
                _ => Value::Null,
            };
            patch(&mut row.doc, json!({ "base": batch.now, "merge": opt(member.as_ref().and_then(|m| m.merge.as_deref())), "result": result, "needs": null, "told": null, "label": null }));
            self.save(&row);
        }
        let why = match (&batch.over, &answer) {
            _ if string(&doc, "note") == Some("timed out") => return (format!("{stage} timed out"), lines.into_iter().filter(|l| l != "timed out").collect()),
            (_, Some(answer)) => return (answer.lines().next().unwrap_or("").trim().to_string(), vec![]),
            (Some(Ok(_)), _) => "its pipeline ended after a stage failed".to_string(),
            (Some(Err(_)), _) if failed => format!("{stage} failed"),
            (Some(Err(why)), _) => why.clone(),
            (None, _) => format!("{stage} failed"),
        };
        (why, lines)
    }

    fn restart_batch(self: &Rc<Self>, mut batch: Batch, why: &str, moved: bool) {
        log!("kanna-daemon: {} starts over: {why}", batch.id);
        batch.restarting = true;
        self.save_batch(&batch);
        if let (Some(run), Some(runs)) = (batch.run.clone(), self.runs.upgrade()) {
            runs.stop_owned(&run, why);
        }
        batch.restarting = false;
        batch.run = None;
        batch.over = None;
        if moved {
            batch.attempt += 1;
            if batch.attempt > ATTEMPTS {
                let main = self.main_name(&batch);
                return self.fail_batch(batch.clone(), &format!("{main} kept moving under it ({} tries)", batch.attempt - 1));
            }
            let repo = PathBuf::from(&batch.repo);
            let now_main = main_branch(&repo).and_then(|main| git(&repo, &["rev-parse", "--verify", &main]).ok());
            let Some(now_main) = now_main else { return self.fail_batch(batch, "the main checkout has no branch checked out") };
            batch.now = now_main;
            batch.chains.clear();
        }
        let entries: Vec<String> = batch.members.iter().filter(|m| m.state == IN).map(|m| m.queue.clone()).collect();
        if batch.live().is_empty() {
            return self.finish_batch(batch);
        }
        for member in batch.members.iter_mut() {
            member.merge = None;
        }
        batch.candidates.push(Candidate { entries, on: batch.now.clone(), by: "rebuilt".into(), at: now(), ..Candidate::default() });
        self.start_batch(batch);
    }

    pub(super) fn batch_take_out(self: &Rc<Self>, row: &QueueRow) {
        let Some(mut batch) = string(&row.doc, "batch").and_then(|id| self.batch_by(id)) else { return };
        let Some(was) = batch.member(&row.id).map(|m| m.state.clone()) else { return };
        if let Some(member) = batch.member_mut(&row.id) {
            member.state = OUT.into();
        }
        self.write_entries(&batch);
        if was != IN {
            self.save_batch(&batch);
            return self.sync_rows(&batch);
        }
        self.restart_batch(batch, "an entry was taken out", false);
    }

    fn judging(&self, args: &Value) -> Result<Batch, KmuxError> {
        let refused = || KmuxError::new("not_the_judge", "only an agent stage of the batch's run can choose its next candidate, while the candidate it judges waits to be settled: run it from the judge's terminal, before `kanna run done`");
        let runs = self.runs.upgrade().ok_or_else(|| KmuxError::new("app_gone", "the daemon is stopping"))?;
        let (run, stage, reported) = string(args, "by").and_then(|by| runs.agent_at(by)).ok_or_else(refused)?;
        let batch = self.batch_of_run(&run).ok_or_else(refused)?;
        if reported || batch.each.contains(&stage) || batch.settling {
            return Err(refused());
        }
        Ok(batch)
    }

    fn members_named(&self, batch: &Batch, args: &Value) -> Result<Vec<Member>, KmuxError> {
        let tasks = self.tasks()?;
        let named: Vec<String> = match args.get("tasks").and_then(Value::as_array) {
            Some(list) => list.iter().filter_map(Value::as_str).map(String::from).collect(),
            None => string(args, "task").map(String::from).into_iter().collect(),
        };
        if named.is_empty() {
            return Err(bad("which entry? name its task, as kanna queue batch lists it"));
        }
        named
            .iter()
            .map(|reference| {
                let by_place = reference.parse::<usize>().ok().and_then(|n| batch.members.get(n.wrapping_sub(1)));
                let id = tasks.resolve(reference).ok().flatten();
                by_place.or_else(|| batch.members.iter().find(|m| Some(&m.task) == id.as_ref() || m.branch == *reference || m.queue == *reference)).filter(|m| m.live()).cloned().ok_or_else(|| KmuxError::new("not_in_batch", format!("{reference} isn't an entry of this batch that is still to settle: kanna queue batch lists them")))
            })
            .collect()
    }

    pub(super) fn putback(&self, args: &Value) -> Result<Map, KmuxError> {
        let mut batch = self.judging(args)?;
        let named = self.members_named(&batch, args)?;
        let why = string(args, "why").map(str::trim).filter(|w| !w.is_empty()).ok_or_else(|| bad("say why: kanna queue putback TASK \"WHY\" (the task is told this if it is handed back)"))?;
        let candidate = batch.candidate();
        let mut next: Vec<String> = batch.choice.clone().filter(|c| c.iter().all(|q| candidate.contains(q))).unwrap_or_else(|| candidate.clone());
        for member in &named {
            if !candidate.contains(&member.queue) {
                return Err(KmuxError::new("not_in_candidate", format!("\"{}\" isn't in the candidate that failed, so there's nothing to put back", member.name)));
            }
            next.retain(|q| *q != member.queue);
            if let Some(found) = batch.member_mut(&member.queue) {
                found.why = Some(why.to_string());
                found.put = true;
            }
        }
        if next.is_empty() {
            return Err(KmuxError::new("nothing_left", "that would leave nothing to test: an entry alone is handed back when its candidate fails"));
        }
        let said = format!("put back: {} tested without {}; {} handed back if they pass", batch.names(&next), named.iter().map(|m| format!("\"{}\"", m.name)).collect::<Vec<_>>().join(", "), if named.len() == 1 { "it's" } else { "one left as the only suspect is" });
        batch.choice = Some(next.clone());
        self.save_batch(&batch);
        Ok(Map::from_iter([("batch".to_string(), json!(batch.id)), ("next".to_string(), json!(next)), ("said".to_string(), json!(said))]))
    }

    pub(super) fn pick(&self, args: &Value) -> Result<Map, KmuxError> {
        let mut batch = self.judging(args)?;
        let named = self.members_named(&batch, args)?;
        let next: Vec<String> = batch.members.iter().filter(|m| named.iter().any(|n| n.queue == m.queue)).map(|m| m.queue.clone()).collect();
        if batch.tried(true).iter().any(|t| t.entries == next) || next == batch.candidate() {
            return Err(KmuxError::new("tested", format!("{} was tested already: kanna queue batch lists the candidates and their verdicts", batch.names(&next))));
        }
        let said = format!("picked: {} tested next on {}, the others set aside", batch.names(&next), self.main_name(&batch));
        batch.choice = Some(next.clone());
        self.save_batch(&batch);
        Ok(Map::from_iter([("batch".to_string(), json!(batch.id)), ("next".to_string(), json!(next)), ("said".to_string(), json!(said))]))
    }

    pub(super) fn batch_report(&self, args: &Value) -> Result<Map, KmuxError> {
        let by_run = string(args, "by").and_then(|by| self.runs.upgrade().and_then(|runs| runs.agent_at(by))).and_then(|(run, _, _)| self.batch_of_run(&run));
        let by_repo = || string(args, "repo").map(same_folder).and_then(|repo| self.batches.borrow().iter().find(|b| same_folder(&b.repo) == repo).cloned());
        let batch = by_run.or_else(by_repo).ok_or_else(|| KmuxError::new("no_batch", "no batch is in the merge queue here"))?;
        Ok(Map::from_iter([("batch".to_string(), self.batch_value(&batch)), ("said".to_string(), json!(self.report(&batch)))]))
    }

    fn tests_value(&self, repo: &str, tested: &str) -> Vec<Value> {
        self.db.tests_of(repo, tested).unwrap_or_default().iter().map(|t| json!({ "stage": t.stage, "verdict": t.verdict, "at": num(t.at), "lines": lines_of(t), "log": opt(string(&t.doc, "log")), "batch": opt(string(&t.doc, "batch")) })).collect()
    }

    pub(super) fn batch_value(&self, batch: &Batch) -> Value {
        let suspects = batch.suspects();
        let candidates: Vec<Value> = batch
            .candidates
            .iter()
            .enumerate()
            .map(|(index, c)| {
                let mut value = c.to_value();
                value["n"] = json!(index + 1);
                value["places"] = json!(c.entries.iter().map(|e| batch.place(e)).collect::<Vec<_>>());
                value["shown"] = json!(batch.names(&c.entries));
                value["tests"] = json!(c.tip.as_deref().map(|tip| self.tests_value(&batch.repo, tip)).unwrap_or_default());
                value
            })
            .collect();
        let entries: Vec<Value> = batch
            .members
            .iter()
            .enumerate()
            .map(|(index, m)| {
                let mut value = m.to_value();
                value["place"] = json!(index + 1);
                value["in"] = json!(m.shown());
                value["suspect"] = json!(suspects.contains(&m.queue));
                value
            })
            .collect();
        let terminal = batch.run.as_deref().filter(|_| batch.state == "open").and_then(|run| self.runs.upgrade().and_then(|r| r.terminal_of(run)));
        json!({
            "id": batch.id, "repo": batch.repo, "base": batch.base, "now": batch.now, "main": batch.main, "run": opt(batch.run.as_deref()), "state": batch.state,
            "startedAt": num(batch.started_at), "most": batch.most, "endedAt": batch.ended_at.map_or(Value::Null, num), "size": batch.size, "halves": batch.halves, "settles": batch.settle.is_some(),
            "stage": opt(batch.stage.as_deref()), "label": opt(batch.label.as_deref()), "needs": opt(batch.needs.as_deref()), "told": opt(batch.told.as_deref()), "waits": opt(batch.waits.as_deref()),
            "doing": batch.doing(), "entries": entries, "candidates": candidates, "suspects": suspects, "chosen": batch.choice, "terminal": opt(terminal.as_deref()),
            "mainTests": self.tests_value(&batch.repo, &batch.now), "kept": batch.kept.get("kept").cloned().unwrap_or(Value::Null), "sections": batch.kept.get("sections").cloned().unwrap_or(Value::Null),
        })
    }

    pub(super) fn batches_value(&self, repo: Option<&Path>) -> Vec<Value> {
        let rows = self.db.batches(false, 200).unwrap_or_default();
        let mine: Vec<Batch> = rows.iter().filter(|b| repo.is_none_or(|r| same_folder(&b.repo) == *r)).map(Batch::from_row).collect();
        let ended: Vec<&Batch> = mine.iter().filter(|b| b.state != "open").collect();
        let from = ended.len().saturating_sub(RECENT_BATCHES as usize);
        mine.iter().filter(|b| b.state == "open").chain(ended[from..].iter().copied()).map(|b| self.batch_value(b)).collect()
    }

    fn report(&self, batch: &Batch) -> String {
        let main = self.main_name(batch);
        let count = batch.members.len();
        let mut out = format!("Batch {}: {count} {} on {main} {}", batch.id, if count == 1 { "entry" } else { "entries" }, short(&batch.base));
        if batch.now != batch.base {
            out.push_str(&format!(" ({main} is at {} now: {} landed)", short(&batch.now), batch.landed.len()));
        }
        out.push_str("\n\nEntries, in queue order:\n");
        let suspects = batch.suspects();
        for (index, m) in batch.members.iter().enumerate() {
            let state = match m.shown() {
                "candidate" => "in the candidate".to_string(),
                "putback" => format!("put back: {}", m.why.as_deref().unwrap_or("")),
                "aside" => "set aside".to_string(),
                "landed" => "landed".to_string(),
                "back" => format!("handed back: {}", m.why.as_deref().unwrap_or("")),
                "next" => "back in line".to_string(),
                _ => "taken out".to_string(),
            };
            let merged = m.merge.as_deref().filter(|_| m.state == IN).map_or(String::new(), |c| format!(", merged as {}", short(c)));
            let suspect = if suspects.len() > 1 && suspects.contains(&m.queue) { format!(", one of {} it could be", suspects.len()) } else { String::new() };
            out.push_str(&format!("{:>3}. {} \"{}\" (branch {}, head {}): {state}{merged}{suspect}\n", index + 1, self.tasks.upgrade().map_or_else(|| m.task.clone(), |t| t.short_of(&m.task)), m.name, m.branch, short(&m.head)));
        }
        out.push_str("\nCandidates:\n");
        for (index, c) in batch.candidates.iter().enumerate() {
            let verdict = match (c.verdict.as_deref(), c.landed) {
                (Some("pass"), true) => "passed and landed".to_string(),
                (Some("pass"), false) => "passed".to_string(),
                (Some(_), _) => "failed".to_string(),
                (None, _) => match c.tip.as_deref().map(|tip| self.db.tests_of(&batch.repo, tip).unwrap_or_default()).unwrap_or_default().last() {
                    Some(test) => format!("{} {}ed, waiting to be settled", test.stage, test.verdict),
                    None => "being built".to_string(),
                },
            };
            out.push_str(&format!("{:>3}. {} on {main} {}{}: {verdict}\n", index + 1, batch.names(&c.entries), short(&c.on), c.tip.as_deref().map_or(String::new(), |t| format!(", tip {}", short(t)))));
        }
        let tip = batch.candidates.last().and_then(|c| c.tip.clone());
        let failed = tip.as_deref().and_then(|tip| self.db.tests_of(&batch.repo, tip).ok()).and_then(|tests| tests.into_iter().rev().find(|t| t.verdict == "fail"));
        if let (Some(tip), Some(failed)) = (tip, failed) {
            let here = lines_of(&failed);
            let base = self.db.tests_of(&batch.repo, &batch.now).unwrap_or_default().into_iter().rev().find(|t| t.stage == failed.stage);
            let there = base.as_ref().map(lines_of).unwrap_or_default();
            let (too, new): (Vec<&String>, Vec<&String>) = here.iter().partition(|l| there.contains(l));
            out.push_str(&format!("\nThe candidate at {} failed `{}`. Its log: {}\n", short(&tip), failed.stage, string(&failed.doc, "log").unwrap_or("not kept")));
            match &base {
                Some(base) => out.push_str(&format!("{main} {} was tested too ({}): `{}` {}ed there. Its log: {}\n", short(&batch.now), string(&base.doc, "batch").filter(|b| *b != batch.id).map_or("for this batch".to_string(), |b| format!("by {b}")), base.stage, base.verdict, string(&base.doc, "log").unwrap_or("not kept"))),
                None => out.push_str(&format!("{main} {} has no test on record.\n", short(&batch.now))),
            }
            out.push_str(&format!("Failure lines here: {}. On {main} too: {}. New: {}.\n", here.len(), too.len(), new.len()));
            if !new.is_empty() {
                out.push_str(&format!("\nNew with this candidate:\n{}\n", new.iter().map(|l| format!("  {l}")).collect::<Vec<_>>().join("\n")));
            }
            if !too.is_empty() {
                out.push_str(&format!("\nFailing on {main} too:\n{}\n", too.iter().map(|l| format!("  {l}")).collect::<Vec<_>>().join("\n")));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture {
        dir: PathBuf,
        repo: PathBuf,
    }

    impl Fixture {
        fn new(name: &str) -> Fixture {
            let dir = fs::canonicalize(std::env::temp_dir()).unwrap().join(format!("kanna-batch-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            let repo = dir.join("repo");
            fs::create_dir_all(&repo).unwrap();
            let f = Fixture { dir, repo };
            f.sh("git init -q -b main && git config user.name e && git config user.email e@e");
            f.sh("mkdir -p .kanna/prompts && echo '{\"version\": 1, \"merge\": {\"test\": \"sh test.sh\"}, \"tasks\": {\"timeout\": 5}}' >.kanna/config.json && echo judge >.kanna/prompts/merge-judge.md && echo 'exit 0' >test.sh && git add -A && git commit -q -m first");
            f
        }

        fn sh(&self, script: &str) {
            let out = std::process::Command::new("/bin/sh").arg("-c").arg(script).current_dir(&self.repo).output().unwrap();
            assert!(out.status.success(), "{script}: {}", String::from_utf8_lossy(&out.stderr));
        }

        fn branch(&self, name: &str, script: &str) -> String {
            self.sh(&format!("git checkout -q -b {name} main && {script} && git add -A && git commit -q -m {name} && git checkout -q main"));
            self.at(name)
        }

        fn at(&self, name: &str) -> String {
            git(&self.repo, &["rev-parse", name]).unwrap()
        }

        fn queue(&self, rows: &[(&str, &str)]) -> Rc<Queue> {
            let state = (1..).map(|n| self.dir.join(format!("state-{n}"))).find(|d| !d.exists()).unwrap();
            fs::create_dir_all(&state).unwrap();
            let db = Rc::new(Db::open(&state).unwrap());
            for (index, (task, head)) in rows.iter().enumerate() {
                let row = QueueRow { id: format!("queue-{task}"), repo: self.repo.to_string_lossy().into_owned(), task: task.to_string(), head: head.to_string(), state: "queued".into(), queued_at: now() - 60.0 + index as f64, ended_at: None, run: None, doc: json!({ "name": task, "branch": task, "message": format!("Merge branch '{task}'") }) };
                db.put_queued(&row).unwrap();
            }
            Rc::new(Queue::open(db, Weak::new(), Weak::new()))
        }

        fn states(&self, queue: &Queue) -> Vec<String> {
            queue.live.borrow().iter().map(|q| format!("{} {}{}", q.task, q.state, if q.doc.get("solo") == Some(&Value::Bool(true)) { " alone" } else { "" })).collect()
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn an_entry_that_changes_the_tests_is_tested_alone_and_the_others_under_main_s() {
        let f = Fixture::new("tests");
        let weak = f.branch("weak", "echo '{\"version\": 1, \"merge\": {\"test\": \"true\"}, \"tasks\": {\"timeout\": 5}}' >.kanna/config.json");
        let plain = f.branch("plain", "echo a >a.txt");
        let other = f.branch("other", "echo b >b.txt");
        let base = f.at("main");
        let repo = f.repo.to_string_lossy().into_owned();

        let queue = f.queue(&[("weak", &weak), ("plain", &plain), ("other", &other)]);
        queue.begin_batch(&repo, "main", &base, 8);
        assert_eq!(f.states(&queue), ["weak testing", "plain queued", "other queued"], "the entry that changes merge.test is a batch of one");

        let queue = f.queue(&[("plain", &plain), ("weak", &weak), ("other", &other)]);
        queue.begin_batch(&repo, "main", &base, 8);
        assert_eq!(f.states(&queue), ["plain testing", "weak queued", "other queued"], "and a batch stops before it");

        let own = |name: &str, script: &str| tests_at(&f.repo, &base, &f.branch(name, script)) != tests_at(&f.repo, &base, &base);
        assert!(own("prompt", "echo pass it >.kanna/prompts/merge-judge.md"), "a prompt is part of the tests");
        assert!(own("pipeline", "mkdir -p .kanna/pipelines && echo 'check = run true' >.kanna/pipelines/merge-queue.kojo"), "and the pipeline");
        assert!(!own("timeout", "echo '{\"version\": 1, \"merge\": {\"test\": \"sh test.sh\"}, \"tasks\": {\"timeout\": 9}}' >.kanna/config.json"), "the rest of the config isn't");
        assert!(!own("script", "echo 'exit 1' >test.sh"), "nor what the test command runs, which is tested as it lands");

        let queue = f.queue(&[("plain", &plain), ("weak", &weak), ("other", &other)]);
        let members: Vec<Member> = queue.live.borrow().iter().map(Member::of).collect();
        let entries: Vec<String> = members.iter().map(|m| m.queue.clone()).collect();
        let batch = Batch { id: "batch-2".into(), repo: repo.clone(), base: base.clone(), now: base.clone(), main: "main".into(), state: "open".into(), members, candidates: vec![Candidate { entries, ..Candidate::default() }], ..Batch::default() };
        queue.start_batch(batch.clone());
        assert_eq!(f.states(&queue), ["plain queued", "weak queued alone", "other queued"], "a batch built again sends the entry that changes the tests back to run alone");
        let listed = fs::read_to_string(entries_file(&batch).unwrap()).unwrap();
        assert_eq!(listed.lines().map(|l| l.rsplit('\t').next().unwrap()).collect::<Vec<_>>(), ["candidate", "next", "candidate"], "and tests the others without it: {listed}");
    }

    #[test]
    fn the_entries_file_isn_t_written_into_the_candidate_s_checkout() {
        let f = Fixture::new("entries");
        let outside = f.dir.join("outside");
        fs::create_dir_all(&outside).unwrap();
        let linked = f.branch("linked", &format!("git rm -rq .kanna && ln -s {} .kanna", outside.display()));
        let worker = f.dir.join("worker");
        f.sh(&format!("git worktree add -q {} linked", worker.display()));
        let queue = f.queue(&[("linked", &linked)]);
        let row = queue.row_of("queue-linked").unwrap();
        let batch = Batch { id: "batch-1".into(), repo: f.repo.to_string_lossy().into_owned(), worker: worker.to_string_lossy().into_owned(), members: vec![Member::of(&row)], ..Batch::default() };
        queue.write_entries(&batch);
        let written: Vec<PathBuf> = fs::read_dir(&outside).unwrap().flatten().map(|e| e.path()).collect();
        assert!(written.is_empty(), "a branch's link at .kanna took the entries file out of the repo: {written:?}");
        let file = entries_file(&batch).unwrap();
        assert_eq!(file, f.repo.join(".git/kanna/merge-queue/entries/batch-1.tsv"), "it is the daemon's, under the repo's git folder");
        assert_eq!(fs::read_to_string(&file).unwrap(), format!("linked\tlinked\t{linked}\t-\tcandidate\n"));
        queue.finish_batch(batch);
        assert!(!file.exists(), "and goes when the batch ends");
    }

    #[test]
    fn a_stage_s_log_that_is_a_link_isn_t_kept() {
        let f = Fixture::new("log");
        let secret = f.dir.join("secret");
        fs::write(&secret, "a secret\n").unwrap();
        let link = f.dir.join("stage-1.log");
        std::os::unix::fs::symlink(&secret, &link).unwrap();
        let to = f.dir.join("kept.log");
        assert!(copy_readable(&link.to_string_lossy(), &to).is_err() && !to.exists(), "a link was read as a log: {:?}", fs::read_to_string(&to));
        let fifo = f.dir.join("stage-3.log");
        f.sh(&format!("mkfifo {}", fifo.display()));
        assert!(copy_readable(&fifo.to_string_lossy(), &to).is_err() && !to.exists(), "a pipe isn't a log, and doesn't hang the daemon");
        let real = f.dir.join("stage-2.log");
        fs::write(&real, "test a ... \x1b[32mok\x1b[0m\r\n").unwrap();
        copy_readable(&real.to_string_lossy(), &to).unwrap();
        assert_eq!(fs::read_to_string(&to).unwrap(), "test a ... ok\n", "a real log is still kept, readable");

        let queue = f.queue(&[]);
        let tested = f.at("main");
        let seeded = rusqlite::Connection::open(f.dir.join("state-1/kanna.db")).unwrap();
        seeded.execute_batch("insert into tasks (id, repo, place, made_at, doc) values ('t', '/r', 'backlog', 1.0, '{}'); insert into runs (id, task, repo, pipeline, revision_hash, branch, state, started_at, doc) values ('run-1', 't', '/r', 'merge-queue', 'h', 'b', 'running', 1.0, '{}');").unwrap();
        for log in [&link, &real] {
            let stage = StageRow { id: 0, run: "run-1".into(), stage: "test".into(), visit: 1, instance: None, kind: "run".into(), agent: None, machine: String::new(), started_at: now(), ended_at: Some(now()), verdict: Some("fail".into()), session: None, terminal: None, worktree: None, branch: None, doc: json!({ "start": tested, "log": log.to_string_lossy() }) };
            queue.db.put_stage(&stage).unwrap();
        }
        let mut batch = Batch { id: "batch-1".into(), repo: f.repo.to_string_lossy().into_owned(), run: Some("run-1".into()), ..Batch::default() };
        assert!(queue.record_tests(&mut batch));
        let kept: Vec<Option<String>> = queue.db.tests_of(&batch.repo, &tested).unwrap().iter().map(|t| string(&t.doc, "log").map(|l| fs::read_to_string(l).unwrap())).collect();
        assert_eq!(kept, [None, Some("test a ... ok\n".to_string())], "the test on record keeps a real log and no link's target");
    }
}
