use crate::origin;
use crate::db::{Db, QueueRow, StageRow};
use crate::runs::{self, Runs, Started};
use crate::task_events::{self, Merged};
use crate::tasks::{self, git, Tasks};
use kanna_mux::json::{json, num, opt, string, Map, Value};
use kanna_mux::{CoreHandle, KmuxError, Responder};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

mod batch;
mod joins;
mod origins;
mod settle;

pub use batch::Batch;
use origins::Landing;

pub const PIPELINE: &str = "merge-queue";

const ATTEMPTS: u64 = 3;

const RETRY: Duration = Duration::from_secs(30);

const LIVE: &[&str] = &["queued", "testing", "landing"];

const FAILURE_LINES: usize = 40;

const KEPT_LOGS: usize = 30;

const PAGE: u64 = 256 * 1024;

pub const WORKER: &str = "merge-queue";

pub const PROMPT: &str = "merge-judge";

pub const RESOLVE_PROMPT: &str = "merge-resolve";

pub const HEAD_VAR: &str = "KANNA_MERGE_HEAD";

pub const MESSAGE_VAR: &str = "KANNA_MERGE_MESSAGE";

pub const TEST_VAR: &str = "KANNA_MERGE_TEST";

pub const MERGE_COMMAND: &str = "git merge --no-ff -m \"$KANNA_MERGE_MESSAGE\" \"$KANNA_MERGE_HEAD\"";

fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

fn bad(message: impl Into<String>) -> KmuxError {
    KmuxError::new("bad_request", message)
}

fn failed(error: impl std::fmt::Display) -> KmuxError {
    KmuxError::new("failed", error.to_string())
}

fn text(doc: &Value, key: &str) -> String {
    string(doc, key).unwrap_or("").to_string()
}

pub const PIPELINE_FILE: &str = ".kanna/pipelines/merge-queue.kojo";

pub const CONFIG_FILE: &str = ".kanna/config.json";

pub const PROMPTS_FOLDER: &str = ".kanna/prompts";

pub const TESTS_FILES: [&str; 2] = [PIPELINE_FILE, CONFIG_FILE];

pub fn merge_test(config: &str) -> Option<String> {
    let value: Value = serde_json::from_str(config).ok()?;
    value.get("merge")?.get("test")?.as_str().map(str::trim).filter(|c| !c.is_empty()).map(String::from)
}

pub fn has_tests(pipeline: Option<&str>, config: Option<&str>) -> bool {
    pipeline.is_some() || config.and_then(merge_test).is_some()
}

fn overlay_live(view: &mut Value, here: &[Value]) {
    let live = |shown: &mut Value| {
        if let Some(row) = here.iter().find(|row| row["id"] == shown["id"]) {
            for key in ["state", "doc", "run", "terminal", "offOrigin", "endedAt"] {
                if let Some(value) = row.get(key) {
                    shown[key] = value.clone();
                }
            }
        }
    };
    for group in view["groups"].as_array_mut().into_iter().flatten().filter(|g| g["here"] == true) {
        group["rows"].as_array_mut().into_iter().flatten().for_each(live);
    }
    view["recent"].as_array_mut().into_iter().flatten().for_each(live);
}

pub fn pipeline_from(pipeline: Option<String>, config: Option<&str>) -> Option<(String, String)> {
    if let Some(text) = pipeline {
        return Some((text, PIPELINE_FILE.to_string()));
    }
    config.and_then(merge_test)?;
    Some((DEFAULT_PIPELINE.to_string(), format!("the default {PIPELINE}.kojo")))
}

pub type Tests = (Option<(String, String)>, Option<String>, BTreeMap<String, String>);

pub struct Merging {
    pub merged: Merged,
    pub pipeline: Option<String>,
    pub config: Option<String>,
}

impl Merging {
    pub fn of(repo: &Path, main: &str, head: &str) -> Result<Merging, String> {
        let merged = task_events::merged(repo, main, head)?;
        let mut files = merged.files(&TESTS_FILES).into_iter();
        let (pipeline, config) = (files.next().flatten(), files.next().flatten());
        Ok(Merging { merged, pipeline, config })
    }

    pub fn has_tests(&self) -> bool {
        has_tests(self.pipeline.as_deref(), self.config.as_deref())
    }

    pub fn pipeline(&self) -> Option<(String, String)> {
        pipeline_from(self.pipeline.clone(), self.config.as_deref())
    }

    pub fn merge_test(&self) -> Option<String> {
        self.config.as_deref().and_then(merge_test)
    }

    pub fn tests(&self) -> Tests {
        (self.pipeline(), self.merge_test(), self.prompts())
    }

    pub fn prompts(&self) -> BTreeMap<String, String> {
        let paths: Vec<String> = self.merged.listed(PROMPTS_FOLDER).into_iter().filter(|p| p.ends_with(".md") && !p[PROMPTS_FOLDER.len() + 1..].contains('/')).collect();
        let names: Vec<&str> = paths.iter().map(String::as_str).collect();
        names.iter().zip(self.merged.files(&names)).filter_map(|(path, text)| Some((Path::new(path).file_stem()?.to_string_lossy().into_owned(), text?))).collect()
    }
}

pub struct Tested<'a> {
    pub name: &'a str,
    pub branch: &'a str,
    pub main: &'a str,
    pub base: &'a str,
    pub head: &'a str,
    pub queue_branch: &'a str,
}

const RESOLVE_TEXT: &str = include_str!("merge_queue/resolve.md");

const JUDGE_TEXT: &str = include_str!("merge_queue/judge.md");

fn fill(template: &str, t: &Tested) -> String {
    [("{main}", t.main), ("{name}", t.name), ("{branch}", t.branch), ("{queue}", t.queue_branch), ("{base}", short(t.base)), ("{head}", short(t.head))].iter().fold(template.to_string(), |text, (key, value)| text.replace(key, value))
}

pub fn resolve_prompt(t: &Tested) -> String {
    fill(RESOLVE_TEXT, t)
}

pub fn judge_prompt(t: &Tested) -> String {
    fill(JUDGE_TEXT, t)
}

pub fn ordinal(n: usize) -> String {
    let suffix = match (n % 10, n % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{n}{suffix}")
}

pub struct Queue {
    db: Rc<Db>,
    tasks: Weak<Tasks>,
    runs: Weak<Runs>,
    live: RefCell<Vec<QueueRow>>,
    batches: RefCell<Vec<Batch>>,
    soon: Cell<bool>,
    retry: Cell<Option<Instant>>,
    pub on_needs: RefCell<Option<Box<dyn Fn(&str, &str, &str)>>>,
    pub origins: origins::Origins,
}

impl Queue {
    pub fn open(db: Rc<Db>, tasks: Weak<Tasks>, runs: Weak<Runs>) -> Queue {
        let live = db.queued(true).unwrap_or_else(|error| {
            log!("kanna-daemon: can't read the merge queue in kanna.db: {error}");
            vec![]
        });
        let mut live = live;
        for row in live.iter_mut() {
            patch(&mut row.doc, json!({ "settled": true }));
        }
        for row in &live {
            log!("kanna-daemon: {} carries on in the merge queue ({}, {})", row.id, row.task, row.state);
        }
        let batches = Queue::open_batches(&db);
        for batch in &batches {
            log!("kanna-daemon: {} carries on in the merge queue ({} entries)", batch.id, batch.live().len());
        }
        let origins = Queue::owing(&db);
        Queue { origins, db, tasks, runs, live: RefCell::new(live), batches: RefCell::new(batches), soon: Cell::new(true), retry: Cell::new(None), on_needs: RefCell::default() }
    }

    pub fn install(self: &Rc<Self>, core: &CoreHandle, runs: &Rc<Runs>) {
        let ending = Rc::downgrade(self);
        *runs.on_end.borrow_mut() = Some(Box::new(move |run, outcome| {
            if let Some(this) = ending.upgrade() {
                this.run_ended(run, outcome);
            }
        }));
        let moving = Rc::downgrade(self);
        *runs.on_moved.borrow_mut() = Some(Box::new(move |run| {
            if let Some(this) = moving.upgrade() {
                this.run_moved(run);
            }
        }));
        let telling = Rc::downgrade(self);
        *runs.on_tell.borrow_mut() = Some(Box::new(move |run, text| {
            if let Some(this) = telling.upgrade() {
                this.run_tells(run, text);
            }
        }));
        let entering = Rc::downgrade(self);
        *runs.on_entries.borrow_mut() = Some(Box::new(move |run| entering.upgrade().map(|this| this.batch_entries(run)).unwrap_or_default()));
        let leaving = Rc::downgrade(self);
        *runs.on_left.borrow_mut() = Some(Box::new(move |run, entry, stage, ended| {
            if let Some(this) = leaving.upgrade() {
                this.entry_left(run, entry, stage, ended);
            }
        }));
        let basing = Rc::downgrade(self);
        *runs.on_base.borrow_mut() = Some(Box::new(move |run, stage| basing.upgrade().and_then(|this| this.base_untested(run, stage))));
        let settling = Rc::downgrade(self);
        *runs.on_settle.borrow_mut() = Some(Box::new(move |run| {
            if let Some(this) = settling.upgrade() {
                this.ask_settle(run);
            }
        }));
        if let Some(tasks) = self.tasks.upgrade() {
            let hooked = Rc::downgrade(self);
            *tasks.queue_hook.borrow_mut() = Some(Rc::new(move |action, args| {
                let Some(this) = hooked.upgrade() else { return Err(KmuxError::new("app_gone", "the daemon is stopping")) };
                match action {
                    "join" => this.take_join(args, true),
                    "join-ref" => this.take_join(args, false),
                    "take-out" => this.cancel_entry(string(args, "queue").unwrap_or_default(), string(args, "by").unwrap_or("another machine")),
                    "records" => {
                        this.records_moved();
                        Ok(Map::new())
                    }
                    _ => Err(KmuxError::new("bad_request", format!("no queue action {action}"))),
                }
            }));
        }
        if let Some(tasks) = self.tasks.upgrade() {
            let hearing = Rc::downgrade(self);
            *tasks.hear_main.borrow_mut() = Some(Rc::new(move |repo, landed| {
                let queue = hearing.upgrade();
                Box::pin(async move {
                    match queue {
                        Some(queue) => queue.hear(repo, landed).await,
                        None => Err("the daemon is stopping".into()),
                    }
                })
            }));
        }
        let this = Rc::downgrade(self);
        core.add_command(
            "queue",
            Rc::new(move |args, responder: Responder| {
                let Some(this) = this.upgrade() else { return responder.reply(Err(KmuxError::new("app_gone", "the daemon is stopping"))) };
                let reply = this.handle(&args);
                responder.reply(reply);
            }),
        );
    }

    fn handle(self: &Rc<Self>, args: &Value) -> Result<Map, KmuxError> {
        match string(args, "action") {
            Some("merge") if args.get("cancel") == Some(&Value::Bool(true)) => self.cancel(args),
            Some("add" | "merge") => self.add(args),
            Some("cancel") => self.cancel(args),
            Some("list") => self.list(args),
            Some("log") => self.log(args),
            Some("putback") => self.putback(args),
            Some("pick") => self.pick(args),
            Some("batch") => self.batch_report(args),
            Some("retry") => self.try_again(args),
            other => Err(bad(format!("unknown queue action {other:?} (add, cancel, list, log, batch, putback, pick or retry)"))),
        }
    }

    fn tasks(&self) -> Result<Rc<Tasks>, KmuxError> {
        self.tasks.upgrade().ok_or_else(|| KmuxError::new("app_gone", "the daemon is stopping"))
    }

    fn task_named(&self, args: &Value) -> Result<String, KmuxError> {
        let tasks = self.tasks()?;
        if let Some(reference) = string(args, "task").filter(|t| !t.is_empty()) {
            return Ok(reference.to_string());
        }
        let by = string(args, "by").and_then(|by| tasks.task_of(by));
        by.or_else(|| string(args, "cwd").and_then(|cwd| tasks.task_in_folder(Path::new(cwd))).map(|e| e.id))
            .ok_or_else(|| bad("which task? run it in the task's terminal, or name it: kanna task merge TASK"))
    }

    pub(crate) fn add(self: &Rc<Self>, args: &Value) -> Result<Map, KmuxError> {
        let tasks = self.tasks()?;
        let reference = self.task_named(args)?;
        let candidate = tasks.merge_candidate(&reference)?;
        let entry = candidate.entry.clone();
        let short = tasks.short_of(&entry.id);
        if let Some(queued) = &entry.queued {
            return Err(KmuxError::new("queued", format!("{short} is in the merge queue already ({queued})")));
        }
        let folder = PathBuf::from(entry.folder.clone().ok_or_else(|| KmuxError::new("not_started", format!("{short} hasn't started: there's nothing to merge")))?);
        let repo = PathBuf::from(&entry.repo);
        if !entry.bases.is_empty() {
            let names: Vec<String> = entry.bases.iter().map(|b| tasks.label_for(&b.id)).collect();
            return Err(KmuxError::new("merges_after", format!("{short} merges after {}, which isn't in main yet: merge it once that lands (you're told when it does)", names.join(", "))));
        }
        let dirty = git(&folder, &["diff", "--name-only", "HEAD"]).map_err(failed)?;
        if !dirty.is_empty() {
            let files: Vec<&str> = dirty.lines().collect();
            return Err(KmuxError::new("uncommitted", format!("{short} has uncommitted changes to {} file{} ({}): commit them first", files.len(), if files.len() == 1 { "" } else { "s" }, files.join(", "))));
        }
        let origin::Main { branch: main, head: main_head, .. } = origin::main_of(&repo).ok_or_else(|| failed(format!("{} has no branch checked out to merge into", repo.display())))?;
        let head = git(&folder, &["rev-parse", "--verify", "HEAD"]).map_err(failed)?;
        let ahead: u64 = git(&repo, &["rev-list", "--count", &format!("{main_head}..{head}")]).ok().and_then(|n| n.parse().ok()).unwrap_or(0);
        if ahead == 0 {
            return Err(KmuxError::new("nothing", format!("{short} has no commits that aren't in {main}")));
        }
        let branch = git(&folder, &["branch", "--show-current"]).unwrap_or_default();
        let merging = Merging::of(&repo, &main_head, &head).map_err(|error| failed(format!("can't merge {short} into {main} to see its tests: {error}")))?;
        if !merging.has_tests() {
            return Err(KmuxError::new("no_tests", format!("{main} merged with {short} has no tests for the merge queue: set merge.test in {CONFIG_FILE} (kanna config schema), or write {PIPELINE_FILE}, and commit it")));
        }
        let name = entry.name.clone().unwrap_or_else(|| short.clone());
        let message = string(args, "message").map(str::trim).filter(|m| !m.is_empty()).map_or_else(|| format!("Merge branch '{branch}': {name}"), |m| if m.starts_with("Merge ") { m.to_string() } else { format!("Merge branch '{branch}': {m}") });
        let by = string(args, "by").unwrap_or("user").to_string();
        if let Some(lands) = self.lands_elsewhere(&repo)? {
            return self.join_out(candidate, lands, head, json!({ "message": message, "by": by, "branch": branch, "name": name, "attempt": 1 }), &main);
        }
        let id = self.db.new_queue_id().map_err(failed)?;
        let row = QueueRow { id: id.clone(), repo: entry.repo.clone(), task: entry.id.clone(), head: head.clone(), state: "queued".into(), queued_at: now(), ended_at: None, run: None, doc: json!({ "message": message, "by": by, "branch": branch, "name": name, "attempt": 1 }) };
        self.db.put_queued(&row).map_err(failed)?;
        let ahead_of: Vec<QueueRow> = self.live.borrow().iter().filter(|q| q.repo == entry.repo).cloned().collect();
        self.live.borrow_mut().push(row);
        log!("kanna-daemon: {} goes into {}'s merge queue as {id}, at {head}", entry.id, entry.repo);
        let weak = Rc::downgrade(self);
        let settling = id.clone();
        tasks.enqueue(candidate, &id, &head, Some(by), move || {
            if let Some(this) = weak.upgrade() {
                this.settle(&settling);
            }
        });
        self.soon.set(true);
        let position = ahead_of.len() + 1;
        let after = ahead_of.last().map(|q| text(&q.doc, "name"));
        let said = match &after {
            Some(after) => format!("{short} \"{name}\" is {} in the merge queue, after \"{after}\": it lands on {main} once the tests pass on top of it. Its agent quits now and its tabs close; if the tests fail it comes back to the Shelf and its agent gets the log.", ordinal(position)),
            None => format!("{short} \"{name}\" is next in the merge queue: it lands on {main} once the tests pass. Its agent quits now and its tabs close; if the tests fail it comes back to the Shelf and its agent gets the log."),
        };
        Ok(Map::from_iter([("queue".to_string(), json!(id)), ("task".to_string(), json!(entry.id)), ("position".to_string(), json!(position)), ("head".to_string(), json!(head)), ("said".to_string(), json!(said))]))
    }

    pub(crate) fn cancel(self: &Rc<Self>, args: &Value) -> Result<Map, KmuxError> {
        let tasks = self.tasks()?;
        let reference = self.task_named(args)?;
        let id = tasks.resolve(&reference)?.ok_or_else(|| KmuxError::new("not_found", format!("no task {reference}")))?;
        let elsewhere = tasks.entry(&id).and_then(|e| e.queued).filter(|queue| !self.live.borrow().iter().any(|q| q.id == *queue));
        if let Some(queue) = elsewhere {
            return self.cancel_elsewhere(&id, &queue, string(args, "by").unwrap_or("user"));
        }
        let row = self.live.borrow().iter().find(|q| q.task == id && !origins::is_join(q)).cloned().ok_or_else(|| KmuxError::new("not_queued", format!("{} isn't in the merge queue", tasks.short_of(&id))))?;
        let by = string(args, "by").unwrap_or("user").to_string();
        self.take_out(&row.id, &by);
        tasks.unqueue(&id, Some(&by));
        Ok(Map::from_iter([("queue".to_string(), json!(row.id)), ("task".to_string(), json!(id)), ("state".to_string(), json!("cancelled"))]))
    }

    fn settle(&self, queue: &str) {
        let Some(mut row) = self.live.borrow().iter().find(|q| q.id == queue).cloned() else { return };
        patch(&mut row.doc, json!({ "settled": true }));
        self.save(&row);
        self.soon.set(true);
    }

    fn take_out(self: &Rc<Self>, queue: &str, why: &str) {
        let Some(mut row) = self.live.borrow().iter().find(|q| q.id == queue).cloned() else { return };
        log!("kanna-daemon: {queue} leaves the merge queue: cancelled by {why}");
        row.state = "cancelled".into();
        row.ended_at = Some(now());
        self.drop_asks(&mut row);
        self.save(&row);
        if string(&row.doc, "batch").is_some() {
            self.batch_take_out(&row);
            return self.soon.set(true);
        }
        if let (Some(run), Some(runs)) = (row.run.clone(), self.runs.upgrade()) {
            runs.stop_owned(&run, "taken out of the merge queue");
        }
        self.release_worker(&row, true);
        self.soon.set(true);
    }

    pub fn task_closed(self: &Rc<Self>, task: &str) {
        let found = self.live.borrow().iter().find(|q| q.task == task && q.state != "landing" && !origins::is_join(q)).map(|q| q.id.clone());
        if let Some(queue) = found {
            self.take_out(&queue, "the task's Done");
        }
    }

    fn list(&self, args: &Value) -> Result<Map, KmuxError> {
        let repo = string(args, "repo").map(same_folder);
        let recent = args.get("recent").and_then(Value::as_u64).map(|n| n as usize);
        let live_only = recent.is_none() && args.get("all") != Some(&Value::Bool(true));
        let rows: Vec<QueueRow> = self.db.queued(live_only).map_err(failed)?.into_iter().filter(|q| repo.as_ref().is_none_or(|r| same_folder(&q.repo) == *r)).collect();
        let rows = match recent {
            Some(most) => {
                let (live, ended): (Vec<QueueRow>, Vec<QueueRow>) = rows.into_iter().partition(|q| LIVE.contains(&q.state.as_str()));
                let mut ended: Vec<QueueRow> = ended.into_iter().filter(|q| matches!(q.state.as_str(), "landed" | "failed")).collect();
                ended.sort_by(|a, b| b.ended_at.unwrap_or(0.0).total_cmp(&a.ended_at.unwrap_or(0.0)));
                ended.truncate(most);
                live.into_iter().chain(ended).collect()
            }
            None => rows,
        };
        let rows: Vec<Value> = rows.iter().map(|row| self.row_shown(row)).collect();
        let mut view = match (repo.as_deref(), self.tasks.upgrade()) {
            (Some(repo), Some(tasks)) => tasks.queue_view(&repo.to_string_lossy()),
            _ => Value::Null,
        };
        overlay_live(&mut view, &rows);
        Ok(Map::from_iter([("queue".to_string(), Value::Array(rows)), ("batches".to_string(), Value::Array(self.batches_value(repo.as_deref()))), ("origins".to_string(), Value::Array(self.origins_value(repo.as_deref()))), ("view".to_string(), view)]))
    }

    fn log(&self, args: &Value) -> Result<Map, KmuxError> {
        let rows = self.db.queued(false).map_err(failed)?;
        let asked = match string(args, "queue") {
            Some(queue) => queue.to_string(),
            None => self.task_named(args).map_err(|_| bad("which entry? give its queue ID or its task"))?,
        };
        let asked = asked.as_str();
        let row = match rows.iter().find(|q| q.id == asked) {
            Some(row) => row.clone(),
            None => {
                let task = self.tasks()?.resolve(asked)?.ok_or_else(|| KmuxError::new("not_found", format!("no merge queue entry or task {asked}")))?;
                rows.into_iter().filter(|q| q.task == task && !origins::is_join(q)).max_by(|a, b| a.queued_at.total_cmp(&b.queued_at)).ok_or_else(|| KmuxError::new("not_found", format!("{asked} hasn't been in the merge queue")))?
            }
        };
        let path = string(&row.doc, "kept").filter(|p| Path::new(p).is_file()).map(String::from);
        let size = path.as_deref().and_then(|p| fs::metadata(p).ok()).map_or(0, |m| m.len());
        let sections = row.doc.get("sections").filter(|s| s.is_array()).cloned().unwrap_or_else(|| match size {
            0 => json!([]),
            _ => json!([{ "stage": opt(string(&row.doc, "logOf")), "label": opt(string(&row.doc, "logOf")), "kind": "run", "from": 0, "to": size }]),
        });
        let picked: Vec<&Value> = match string(args, "stage") {
            Some(stage) => sections.as_array().into_iter().flatten().filter(|s| s["stage"].as_str() == Some(stage) || s["label"].as_str() == Some(stage)).collect(),
            None => vec![],
        };
        if string(args, "stage").is_some() && picked.is_empty() {
            return Err(KmuxError::new("not_found", format!("{} has no stage {} with output: {}", row.id, string(args, "stage").unwrap_or(""), sections.as_array().into_iter().flatten().filter_map(|s| s["stage"].as_str()).collect::<Vec<_>>().join(", "))));
        }
        let limit = args.get("to").and_then(Value::as_u64).or_else(|| picked.first().and_then(|s| s["to"].as_u64())).unwrap_or(size).min(size);
        let from = args.get("from").and_then(Value::as_u64).or_else(|| picked.first().and_then(|s| s["from"].as_u64())).unwrap_or(0).min(limit);
        let most = args.get("bytes").and_then(Value::as_u64).unwrap_or(PAGE).max(1);
        let (text, to) = path.as_deref().map_or((String::new(), from), |p| page(Path::new(p), from, limit, most));
        Ok(Map::from_iter([
            ("queue".to_string(), json!(row.id)),
            ("task".to_string(), json!(row.task)),
            ("state".to_string(), json!(row.state)),
            ("path".to_string(), opt(path.as_deref())),
            ("size".to_string(), json!(size)),
            ("sections".to_string(), sections),
            ("from".to_string(), json!(from)),
            ("to".to_string(), json!(to)),
            ("more".to_string(), json!(to < limit)),
            ("text".to_string(), json!(text)),
        ]))
    }

    fn kept_folder(&self, row: &QueueRow) -> Option<PathBuf> {
        let common = git(Path::new(&row.repo), &["rev-parse", "--path-format=absolute", "--git-common-dir"]).ok()?;
        let dir = Path::new(&common).join("kanna/merge-queue");
        fs::create_dir_all(&dir).ok()?;
        Some(dir)
    }

    fn write_output(&self, row: &mut QueueRow) -> bool {
        let Some(run) = row.run.clone() else { return false };
        let stages = self.db.stages(&run).unwrap_or_default();
        let done = |s: &&StageRow| matches!(s.kind.as_str(), "run" | "agent") && (s.ended_at.is_some() || s.doc.get("paused").is_some_and(Value::is_object));
        let ended: Vec<&StageRow> = stages.iter().filter(done).collect();
        let source = |s: &StageRow| string(&s.doc, if s.kind == "agent" { "output" } else { "log" }).map(String::from);
        let of = |s: &&StageRow| format!("{}:{}:{}:{}", s.id, s.verdict.as_deref().unwrap_or("paused"), s.doc.get("answer").map_or(0, |a| a.to_string().len()), source(s).and_then(|p| fs::metadata(p).ok()).map_or(0, |m| m.len()));
        let signature = ended.iter().map(of).collect::<Vec<_>>().join(" ");
        if ended.is_empty() || string(&row.doc, "outputOf") == Some(signature.as_str()) {
            return false;
        }
        let answers: Vec<(String, String)> = ended.iter().filter(|s| s.kind == "agent").filter_map(|s| Some((format!("{} \u{b7} {}", self.shown(row, &s.stage), said(s)), string(&s.doc, "answer").map(str::trim).filter(|a| !a.is_empty())?.to_string()))).collect();
        let outputs: Vec<(Value, String, Vec<u8>)> = ended
            .iter()
            .map(|s| {
                let visit = match &s.instance {
                    Some(instance) => format!(" \u{b7} {instance}"),
                    None if s.visit > 1 => format!(" \u{b7} visit {}", s.visit),
                    None => String::new(),
                };
                let bytes = source(s).and_then(|p| read_file(&p).ok()).unwrap_or_else(|| b"It kept no output.".to_vec());
                (json!({ "stage": s.stage, "label": self.label_of(row, &s.stage), "kind": s.kind, "visit": s.visit, "verdict": opt(s.verdict.as_deref()) }), format!("{}{visit} \u{b7} {}", self.shown(row, &s.stage), said(s)), bytes)
            })
            .collect();
        let (whole, sections) = kept_output(&answers, &outputs);
        let Some(dir) = self.kept_folder(row) else { return false };
        let to = dir.join(format!("{}.log", row.id));
        let fresh = !to.exists();
        if let Err(error) = fs::write(&to, &whole) {
            log!("kanna-daemon: can't keep {}'s output in {}: {error}", row.id, to.display());
            return false;
        }
        patch(&mut row.doc, json!({ "kept": to.to_string_lossy(), "sections": sections, "outputOf": signature }));
        if fresh {
            let mut logs: Vec<(SystemTime, PathBuf)> = fs::read_dir(&dir).into_iter().flatten().flatten().filter(|f| f.path().extension().is_some_and(|e| e == "log")).filter_map(|f| Some((f.metadata().ok()?.modified().ok()?, f.path()))).collect();
            logs.sort_by(|a, b| b.0.cmp(&a.0));
            for (_, old) in logs.into_iter().skip(KEPT_LOGS) {
                let _ = fs::remove_file(old);
            }
        }
        true
    }

    fn keep_asks(&self, row: &mut QueueRow, said: &str) {
        let Some(dir) = self.kept_folder(row) else { return };
        let to = dir.join(format!("{}.md", row.id));
        let task = self.tasks.upgrade().map_or_else(|| row.task.clone(), |t| t.short_of(&row.task));
        if fs::write(&to, asks_text(&text(&row.doc, "name"), said, row.run.as_deref().unwrap_or("RUN"), &task)).is_ok() {
            patch(&mut row.doc, json!({ "asks": to.to_string_lossy() }));
        }
    }

    fn drop_asks(&self, row: &mut QueueRow) {
        if let Some(asks) = string(&row.doc, "asks").map(String::from) {
            let _ = fs::remove_file(asks);
            patch(&mut row.doc, json!({ "asks": null }));
        }
    }

    fn save(&self, row: &QueueRow) {
        if let Err(error) = self.db.put_queued(row) {
            log!("kanna-daemon: couldn't save {} in kanna.db: {error}", row.id);
        }
        if joins::joined(row) && !LIVE.contains(&row.state.as_str()) {
            if let Some(inbound) = string(&row.doc, "inbound") {
                let _ = git(Path::new(&row.repo), &["update-ref", "-d", inbound]);
            }
            if let Some(pushed) = string(&row.doc, "pushed").map(String::from) {
                let (remote, path) = (self.origins.remote(), PathBuf::from(&row.repo));
                crate::runtime::spawn("a merge's ref on origin", async move {
                    let dropping = pushed.clone();
                    if let Some(Err(why)) = crate::runtime::off_loop(move || remote.drop_ref(&path, &dropping)).await {
                        log!("kanna-daemon: couldn't delete {pushed} on origin: {why}");
                    }
                });
            }
        }
        let mut live = self.live.borrow_mut();
        match LIVE.contains(&row.state.as_str()) {
            true => {
                if let Some(at) = live.iter_mut().find(|q| q.id == row.id) {
                    *at = row.clone();
                }
            }
            false => live.retain(|q| q.id != row.id),
        }
        drop(live);
        if let Some(tasks) = self.tasks.upgrade() {
            tasks.publish_queue_row(&row.repo, &self.row_shown(row));
            tasks.queue_moved();
        }
    }

    fn row_shown(&self, row: &QueueRow) -> Value {
        let mut value = row_value(row);
        let terminal = row.run.as_deref().filter(|_| row.state == "testing").and_then(|run| self.runs.upgrade().and_then(|r| r.terminal_of(run)));
        value["terminal"] = opt(terminal.as_deref());
        value["offOrigin"] = json!(self.off_origin(row));
        value
    }

    pub fn tick(self: &Rc<Self>) -> Option<Instant> {
        let due = self.retry.get().is_some_and(|at| at <= Instant::now());
        if self.soon.replace(false) || due {
            self.retry.set(None);
            self.step();
        }
        if self.soon.get() {
            return Some(Instant::now());
        }
        self.retry.get()
    }

    fn step(self: &Rc<Self>) {
        self.move_to_landing();
        self.step_joins();
        if let Some(tasks) = self.tasks.upgrade() {
            tasks.resend_cancels();
        }
        self.step_origins();
        let rows = self.live.borrow().clone();
        let mut repos: Vec<String> = vec![];
        for row in &rows {
            if !repos.contains(&row.repo) {
                repos.push(row.repo.clone());
            }
        }
        for batch in self.batches.borrow().clone() {
            if !repos.contains(&batch.repo) {
                repos.push(batch.repo.clone());
            }
        }
        for repo in repos {
            let mut mine: Vec<&QueueRow> = rows.iter().filter(|q| q.repo == repo).collect();
            mine.sort_by(|a, b| batch::line(a).total_cmp(&batch::line(b)));
            if let Some(landing) = mine.iter().find(|q| q.state == "landing") {
                self.land(&landing.id);
                continue;
            }
            if let Some(batch) = self.batch_in(&repo) {
                self.step_batch(&batch);
                continue;
            }
            if let Some(testing) = mine.iter().find(|q| q.state == "testing") {
                match string(&testing.doc, "batch") {
                    Some(gone) => {
                        log!("kanna-daemon: {} was in {gone}, which is over, so it's back in line", testing.id);
                        let mut row = (*testing).clone();
                        row.state = "queued".into();
                        row.run = None;
                        patch(&mut row.doc, json!({ "batch": null, "settled": true, "stage": null, "label": null, "in": null }));
                        self.save(&row);
                        self.soon.set(true);
                    }
                    None => self.check_run(testing),
                }
                continue;
            }
            if let Some(next) = mine.iter().find(|q| q.state == "queued") {
                if next.doc.get("settled") == Some(&Value::Bool(true)) && self.based(&repo) {
                    self.begin(&next.id);
                }
            }
        }
    }

    fn check_run(self: &Rc<Self>, row: &QueueRow) {
        let Some(run) = row.run.clone() else { return };
        let found = self.db.runs(Some(&row.repo)).ok().and_then(|r| r.into_iter().find(|r| r.id == run));
        match found {
            Some(r) if runs::LIVE.contains(&r.state.as_str()) => {}
            Some(r) if r.state == "done" => {
                let head = git(Path::new(&row.repo), &["rev-parse", "--verify", &format!("refs/heads/{}", r.branch)]);
                self.run_ended(&run, head);
            }
            Some(r) => self.run_ended(&run, Err(string(&r.doc, "why").unwrap_or("the run stopped").to_string())),
            None => self.run_ended(&run, Err("its run is gone".into())),
        }
    }

    fn begin(self: &Rc<Self>, queue: &str) {
        let Some(mut row) = self.live.borrow().iter().find(|q| q.id == queue).cloned() else { return };
        let repo = PathBuf::from(&row.repo);
        let Some(origin::Main { branch: main, head: base, .. }) = origin::main_of(&repo) else { return self.fail(&row.id, "the main checkout has no branch checked out", vec![]) };
        if let Some(size) = Merging::of(&repo, &base, &row.head).ok().and_then(|merging| merging.pipeline()).and_then(|(text, _)| batch::batch_size(&text)) {
            return self.begin_batch(&row.repo, &main, &base, size);
        }
        let attempt = row.doc.get("attempt").and_then(Value::as_u64).unwrap_or(1);
        let mut n = 1;
        while n < 1000 && git(&repo, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/queue/{}-{n}", row.task)]).is_ok() {
            n += 1;
        }
        let branch = format!("queue/{}-{n}", row.task);
        let worker = match prepare_worker(&repo, &branch, &base) {
            Ok(worker) => worker,
            Err(error) => return self.fail(&row.id, &format!("can't get the queue's worktree ready: {error}"), vec![]),
        };
        let message = text(&row.doc, "message");
        let merging = match Merging::of(&repo, &base, &row.head) {
            Ok(merging) => merging,
            Err(error) => {
                self.save(&row);
                return self.fail(&row.id, &format!("can't merge it into {main} to read its pipeline: {error}"), vec![]);
            }
        };
        let own = merging.pipeline.is_some();
        patch(&mut row.doc, json!({ "worker": worker, "queueBranch": branch, "base": base, "main": main, "own": own, "merge": null, "stage": null, "label": null, "labels": null, "result": null, "answers": null, "resolved": null, "conflicts": null, "logs": null, "logOf": null, "needs": null, "told": null, "asks": null }));
        let Some((pipeline, shown)) = merging.pipeline() else {
            self.save(&row);
            return self.fail(&row.id, &format!("{main} merged with it has no tests for the merge queue any more: set merge.test, or write {PIPELINE_FILE}"), vec![]);
        };
        patch(&mut row.doc, json!({ "since": now(), "attempt": attempt, "labels": labels(&pipeline) }));
        let mut prompts = merging.prompts();
        let tested = Tested { name: &text(&row.doc, "name"), branch: &text(&row.doc, "branch"), main: &main, base: &base, head: &row.head, queue_branch: &branch };
        prompts.entry(RESOLVE_PROMPT.to_string()).or_insert_with(|| resolve_prompt(&tested));
        prompts.entry(PROMPT.to_string()).or_insert_with(|| judge_prompt(&tested));
        let mut env = BTreeMap::from([(HEAD_VAR.to_string(), row.head.clone()), (MESSAGE_VAR.to_string(), message.clone())]);
        if let Some(command) = merging.merge_test() {
            env.insert(TEST_VAR.to_string(), command);
        }
        match self.start_run(&mut row, pipeline, shown, &base, message.clone(), prompts, env) {
            Ok(run) => log!("kanna-daemon: {} tests {} on {main} {} as {run}", row.id, row.task, short(&base)),
            Err(error) => {
                self.save(&row);
                self.fail(&row.id, &format!("its pipeline can't run: {error}"), vec![]);
            }
        }
    }

    fn start_run(&self, row: &mut QueueRow, pipeline: String, shown: String, base: &str, request: String, prompts: BTreeMap<String, String>, env: BTreeMap<String, String>) -> Result<String, String> {
        let runs = self.runs.upgrade().ok_or("the daemon is stopping")?;
        let started = Started {
            task: row.task.clone(),
            repo: row.repo.clone(),
            worker: text(&row.doc, "worker"),
            branch: text(&row.doc, "queueBranch"),
            base: base.to_string(),
            text: pipeline,
            shown,
            name: PIPELINE.into(),
            request,
            prompts,
            owner: Some(runs::QUEUE.into()),
            env,
            by: row.id.clone(),
            agent: false,
        };
        let run = runs.start_owned(started).map_err(|e| e.message)?;
        row.state = "testing".into();
        row.run = Some(run.clone());
        self.save(row);
        Ok(run)
    }

    fn run_moved(&self, run: &str) {
        if self.batches.try_borrow().is_ok_and(|batches| batches.iter().any(|b| b.run.as_deref() == Some(run))) {
            return self.batch_moved(run);
        }
        let Some(mut row) = self.live.try_borrow().ok().and_then(|live| live.iter().find(|q| q.run.as_deref() == Some(run) && q.state == "testing").cloned()) else { return };
        let Some(place) = self.runs.upgrade().and_then(|runs| runs.place_of(run)) else { return };
        let needs = place.why.filter(|_| matches!(place.state.as_str(), "paused" | "waiting"));
        let stage = place.stage.or_else(|| string(&row.doc, "stage").map(String::from));
        let wrote = self.write_output(&mut row);
        if string(&row.doc, "stage") == stage.as_deref() && string(&row.doc, "needs") == needs.as_deref() {
            if wrote {
                self.save(&row);
            }
            return;
        }
        let told = needs.as_ref().and_then(|_| string(&row.doc, "told").map(String::from));
        let label = stage.as_deref().and_then(|s| row.doc.get("labels").and_then(|l| l.get(s)).cloned()).unwrap_or(Value::Null);
        patch(&mut row.doc, json!({ "stage": opt(stage.as_deref()), "label": label, "needs": opt(needs.as_deref()), "told": opt(told.as_deref()) }));
        self.save(&row);
    }

    fn run_tells(&self, run: &str, said: &str) {
        if self.batch_of_run(run).is_some() {
            return self.batch_tells(run, said);
        }
        let Some(mut row) = self.live.borrow().iter().find(|q| q.run.as_deref() == Some(run) && q.state == "testing").cloned() else { return };
        let why = self.runs.upgrade().and_then(|runs| runs.place_of(run)).and_then(|p| p.why).unwrap_or_else(|| said.lines().next().unwrap_or("").to_string());
        log!("kanna-daemon: {} waits for you: {why}", row.id);
        patch(&mut row.doc, json!({ "needs": why, "told": said }));
        self.write_output(&mut row);
        self.keep_asks(&mut row, said);
        self.save(&row);
        let name = text(&row.doc, "name");
        if let Some(tasks) = self.tasks.upgrade() {
            tasks.queue_needs(&row.task, &row.id, &needs_you(&name, &tasks.short_of(&row.task), said));
        }
        if let Some(on_needs) = self.on_needs.borrow().as_ref() {
            on_needs(&row.id, &format!("\u{201C}{name}\u{201D} waits in the merge queue"), &why);
        }
    }

    fn run_ended(self: &Rc<Self>, run: &str, outcome: Result<String, String>) {
        if self.batch_of_run(run).is_some() {
            return self.batch_ended(run, outcome);
        }
        let Some(mut row) = self.live.borrow().iter().find(|q| q.run.as_deref() == Some(run)).cloned() else { return };
        if row.state != "testing" {
            return;
        }
        let stages = self.db.stages(run).unwrap_or_default();
        let ended = |s: &&crate::db::StageRow| s.verdict.as_deref() != Some("interrupted");
        let last = stages.iter().rev().find(|s| matches!(s.kind.as_str(), "run" | "agent") && ended(s)).cloned();
        let logged = stages.iter().rev().filter(|s| s.kind == "run" && ended(s)).find_map(|s| string(&s.doc, "log").filter(|l| Path::new(l).is_file()).map(|l| (s.stage.clone(), l.to_string())));
        if let Some((stage, log)) = &logged {
            self.keep_log(&mut row, stage, log);
            patch(&mut row.doc, json!({ "logOf": stage }));
        }
        self.write_output(&mut row);
        let worker = text(&row.doc, "worker");
        let conflicted = (!worker.is_empty()).then(|| conflicted(Path::new(&worker))).unwrap_or_default();
        if let Ok(tested) = &outcome {
            let merge = merge_commit(Path::new(&row.repo), &text(&row.doc, "base"), &row.head, tested);
            patch(&mut row.doc, json!({ "merge": opt(merge.as_deref()) }));
        }
        let conflicts = task_events::conflicts(Path::new(&row.repo), &text(&row.doc, "base"), &row.head).unwrap_or_default();
        let resolved = !conflicts.is_empty();
        let failed = last.as_ref().is_some_and(|s| s.verdict.as_deref() == Some("fail"));
        let stage = last.as_ref().map_or("its pipeline".to_string(), |s| self.shown(&row, &s.stage));
        let doc = last.as_ref().map_or(Value::Null, |s| s.doc.clone());
        let answer_of = |s: &crate::db::StageRow| string(&s.doc, "answer").unwrap_or("").trim().to_string();
        let mut answers: Vec<Value> = Vec::new();
        for s in stages.iter().filter(|s| s.kind == "agent" && ended(s) && matches!(s.verdict.as_deref(), Some("pass" | "fail"))) {
            let answer = answer_of(s);
            answers.retain(|a| a["stage"] != s.stage.as_str());
            if !answer.is_empty() {
                answers.push(json!({ "stage": s.stage, "label": self.label_of(&row, &s.stage), "verdict": s.verdict, "answer": answer }));
            }
        }
        let refused = last.as_ref().filter(|s| failed && s.kind == "agent").map(|s| (s.stage.clone(), answer_of(s))).filter(|(_, a)| !a.is_empty());
        patch(&mut row.doc, json!({ "needs": null, "told": null, "label": null, "answers": answers, "conflicts": conflicts }));
        self.drop_asks(&mut row);
        self.save(&row);
        let lines: Vec<String> = string(&doc, "feedback").unwrap_or("").lines().map(String::from).collect();
        let timed_out = string(&doc, "note") == Some("timed out");
        let main = text(&row.doc, "main");
        let main = if main.is_empty() { "main".to_string() } else { main };
        match outcome {
            Ok(head) if !failed => {
                patch(&mut row.doc, json!({ "resolved": resolved }));
                self.pass(row, &head)
            }
            _ if timed_out => self.fail(&row.id, &format!("{stage} timed out"), lines.into_iter().filter(|l| l != "timed out").collect()),
            _ if refused.is_some() => {
                let (by, note) = refused.unwrap_or_default();
                let first = note.lines().next().map(str::trim).filter(|l| !l.is_empty()).unwrap_or("").to_string();
                let label = self.label_of(&row, &by);
                patch(&mut row.doc, json!({ "result": { "verdict": "fail", "note": note, "stage": by, "label": label } }));
                self.save(&row);
                self.fail(&row.id, &first, vec![])
            }
            _ if failed && !conflicted.is_empty() => self.fail(&row.id, &format!("it conflicts with {main} in {}", conflicted.join(", ")), lines),
            Ok(_) => self.fail(&row.id, "its pipeline ended after a stage failed", lines),
            Err(_) if failed => self.fail(&row.id, &format!("{stage} failed"), lines),
            Err(why) => self.fail(&row.id, &why, lines),
        }
    }

    fn label_of(&self, row: &QueueRow, stage: &str) -> Value {
        row.doc.get("labels").and_then(|l| l.get(stage)).filter(|l| l.is_string()).cloned().unwrap_or(Value::Null)
    }

    fn shown(&self, row: &QueueRow, stage: &str) -> String {
        self.label_of(row, stage).as_str().map_or_else(|| stage.to_string(), String::from)
    }

    fn pass(self: &Rc<Self>, mut row: QueueRow, tested: &str) {
        log!("kanna-daemon: {}'s pipeline passed at {tested}, so it lands", row.id);
        row.state = "landing".into();
        patch(&mut row.doc, json!({ "tested": tested, "result": null }));
        self.save(&row);
        self.soon.set(true);
    }

    fn keep_log(&self, row: &mut QueueRow, name: &str, path: &str) {
        let Some(folder) = self.tasks.upgrade().and_then(|t| t.entry(&row.task)).and_then(|e| e.folder).map(PathBuf::from) else { return };
        let dir = folder.join(format!(".kanna/tmp/{}", row.id));
        let to = dir.join(format!("{name}.log"));
        if fs::create_dir_all(&dir).is_ok() && copy_readable(path, &to).is_ok() {
            let mut logs = row.doc.get("logs").filter(|l| l.is_object()).cloned().unwrap_or_else(|| json!({}));
            logs[name] = json!(to.to_string_lossy());
            patch(&mut row.doc, json!({ "logs": logs }));
            self.save(row);
        }
    }

    fn land(self: &Rc<Self>, queue: &str) {
        let Some(mut row) = self.live.borrow().iter().find(|q| q.id == queue).cloned() else { return };
        let repo = PathBuf::from(&row.repo);
        let (base, tested) = (text(&row.doc, "base"), text(&row.doc, "tested"));
        let Some(main) = origin::main_of(&repo).map(|main| main.branch) else {
            return self.wait_landing(&mut row, "the main checkout has no branch checked out");
        };
        let is_ancestor = |a: &str, b: &str| origin::contains(&repo, a, b);
        if tested.is_empty() || !is_ancestor(&row.head, &tested) || !is_ancestor(&base, &tested) {
            return self.fail(&row.id, &format!("its pipeline ended on {}, which doesn't hold both {main} at {} and the branch: the merge wasn't committed, or the repo's merge-queue.kojo doesn't merge the branch (the default one starts with merge = run {MERGE_COMMAND})", short(&tested), short(&base)), vec![]);
        }
        match self.land_on_main(&row.repo, &base, &tested) {
            Landing::Landed(at) => self.landed(&mut row, &main, &at),
            Landing::Pushing => {}
            Landing::Wait(why) => self.wait_landing(&mut row, &why),
            Landing::Refused(why) => {
                let why = refused(&main, &why);
                if string(&row.doc, "needs") == Some(why.as_str()) {
                    return;
                }
                patch(&mut row.doc, json!({ "why": why, "needs": why }));
                self.save(&row);
                let (repo, task, name) = (row.repo.clone(), row.task.clone(), text(&row.doc, "name"));
                self.refused_landing(&repo, &row.id, &task, &name, &why);
            }
            Landing::Moved => {
                let attempt = row.doc.get("attempt").and_then(Value::as_u64).unwrap_or(1);
                self.release_worker(&row, true);
                self.moved_under(&row.repo, &row.id, &text(&row.doc, "name"), &main, attempt);
                row.state = "queued".into();
                row.run = None;
                patch(&mut row.doc, json!({ "attempt": attempt + 1, "tested": null, "stage": null, "why": null, "needs": null }));
                self.save(&row);
                self.soon.set(true);
            }
        }
    }

    fn moved_under(&self, repo: &str, queue: &str, name: &str, main: &str, attempt: u64) {
        log!("kanna-daemon: {main} moved under {queue}, so it's tested again on the new {main}");
        if attempt % ATTEMPTS == 0 {
            self.says(repo, &format!("{main} has moved {attempt} times while \"{name}\" was tested in the merge queue, so it's being tested again. It stays in the queue; something else pushes to {main} often."));
        }
    }

    fn refused_landing(&self, repo: &str, queue: &str, task: &str, name: &str, why: &str) {
        log!("kanna-daemon: {queue} waits to land in {repo}: {why}");
        if let Some(tasks) = self.tasks.upgrade() {
            tasks.queue_says(repo, queue, &format!("\"{name}\" passed its tests in the merge queue but can't land: {why}. The queue tries again every 5 minutes, and the entries behind it wait. `kanna task merge --cancel {}` takes it out of the queue instead.", tasks.short_of(task)));
        }
        if let Some(on_needs) = self.on_needs.borrow().as_ref() {
            on_needs(queue, &format!("\u{201C}{name}\u{201D} can't land"), why);
        }
    }

    fn wait_landing(&self, row: &mut QueueRow, why: &str) {
        if text(&row.doc, "why") != why {
            log!("kanna-daemon: {} waits to land: {why}", row.id);
        }
        patch(&mut row.doc, json!({ "why": why }));
        self.save(row);
        self.later(Instant::now() + RETRY);
    }

    pub fn refs_moved(&self) {
        self.origins_moved();
        if self.live.borrow().iter().any(|q| q.state == "landing") {
            self.soon.set(true);
        }
    }

    fn landed(self: &Rc<Self>, row: &mut QueueRow, main: &str, at: &str) {
        log!("kanna-daemon: {} landed: {main} is at {at}", row.id);
        row.state = "landed".into();
        row.ended_at = Some(now());
        patch(&mut row.doc, json!({ "landed": at, "why": null }));
        self.save(row);
        if let Some(run) = &row.run {
            let mut landed = json!({ "landedAt": row.ended_at, "landedBy": "queue" });
            if text(&row.doc, "tested") == at {
                landed["landing"] = json!(at);
            }
            if let Err(error) = self.db.patch_run(run, &landed) {
                log!("kanna-daemon: couldn't save when {run} landed: {error}");
            }
        }
        self.release_worker(row, true);
        if let Some(tasks) = self.tasks.upgrade().filter(|_| !origins::is_join(row) && !joins::joined(row)) {
            tasks.landed(&row.task);
        }
        self.soon.set(true);
    }

    fn release_worker(&self, row: &QueueRow, drop_branch: bool) {
        let worker = text(&row.doc, "worker");
        if worker.is_empty() || !Path::new(&worker).is_dir() {
            return;
        }
        let worktree = Path::new(&worker);
        let _ = git(worktree, &["merge", "--abort"]);
        if let Err(error) = git(worktree, &["checkout", "-q", "-f", "--detach"]) {
            log!("kanna-daemon: {}'s worktree {worker} stays on its branch: {error}", row.id);
            return;
        }
        let branch = text(&row.doc, "queueBranch");
        if drop_branch && !branch.is_empty() {
            let _ = git(Path::new(&row.repo), &["branch", "-D", &branch]);
        }
    }

    pub(crate) fn fail(self: &Rc<Self>, queue: &str, why: &str, lines: Vec<String>) {
        let Some(mut row) = self.live.borrow().iter().find(|q| q.id == queue).cloned() else { return };
        log!("kanna-daemon: {queue} failed: {why}");
        self.release_worker(&row, false);
        let logs = row.doc.get("logs").cloned().unwrap_or(Value::Null);
        let log_of = text(&row.doc, "logOf");
        let kept = logs.get(&log_of).and_then(Value::as_str).map(String::from);
        row.state = "failed".into();
        row.ended_at = Some(now());
        patch(&mut row.doc, json!({ "why": why, "log": opt(kept.as_deref()), "feedback": lines.join("\n") }));
        self.save(&row);
        let main = text(&row.doc, "main");
        let main = if main.is_empty() { "main".to_string() } else { main };
        let base = text(&row.doc, "base");
        let merge = text(&row.doc, "merge");
        let branch = text(&row.doc, "branch");
        let mut said = format!("\"{}\" didn't merge: {why}.", text(&row.doc, "name"));
        if !base.is_empty() {
            said.push_str(&format!(" It was tested on {main} {} + {branch}", short(&base)));
            if !merge.is_empty() {
                said.push_str(&format!(" (merge commit {})", short(&merge)));
            }
            said.push('.');
        }
        match string(&row.doc, "batchNote") {
            Some(note) => said.push_str(note),
            None => said.push_str(&format!(" {main} is unchanged and your branch is as you left it.")),
        }
        if let Some(kept) = &kept {
            said.push_str(&format!(" The log of {}: {kept}.", self.shown(&row, &log_of)));
        }
        let result = row.doc.get("result").filter(|r| r.is_object());
        let note = result.and_then(|r| r["note"].as_str()).filter(|n| !n.is_empty());
        let by = result.and_then(|r| r["stage"].as_str()).map(|s| self.shown(&row, s));
        let shown: Vec<&String> = lines.iter().take(FAILURE_LINES).collect();
        let conflicts: Vec<&str> = row.doc.get("conflicts").and_then(Value::as_array).map(|c| c.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
        if !conflicts.is_empty() && !why.starts_with("it conflicts with ") {
            said.push_str(&format!(" It conflicts with {main} in {}.", conflicts.join(", ")));
        }
        match (note, by) {
            (Some(note), Some(by)) => said.push_str(&format!(" It stopped at {by}:\n\n{note}\n\n")),
            _ if !shown.is_empty() => said.push_str(&format!(" The failures:\n\n{}\n\n", shown.iter().map(|s| s.as_str()).collect::<Vec<_>>().join("\n"))),
            _ => said.push(' '),
        }
        let conflict = !conflicts.is_empty() || why.starts_with("it conflicts with ");
        said.push_str(&match conflict {
            true => format!("Merge {main} into your branch, resolve the conflicts as both sides mean them, rerun your tests and commit, then kanna task merge again."),
            false => format!("Fix it on your branch (merge {main} first if it moved), then kanna task merge again."),
        });
        if origins::is_join(&row) {
            self.unjoined(&row, why, &lines.iter().take(FAILURE_LINES).cloned().collect::<Vec<_>>().join("\n"));
            return self.soon.set(true);
        }
        let verdict = result.and_then(|r| r["verdict"].as_str());
        let failure = json!({ "why": why, "queue": queue, "run": opt(row.run.as_deref()), "log": opt(kept.as_deref()), "at": num(now()), "verdict": opt(verdict), "note": opt(note) });
        if joins::joined(&row) {
            patch(&mut row.doc, json!({ "failure": failure, "said": said }));
            self.save(&row);
            return self.soon.set(true);
        }
        if let Some(tasks) = self.tasks.upgrade() {
            tasks.merge_failed(&row.task, queue, failure, &said);
        }
        self.soon.set(true);
    }
}

fn refused(main: &str, why: &str) -> String {
    format!("origin refuses the push to {main}: {why}")
}

fn read_file(from: &str) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;
    let mut file = fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(from)?;
    if !file.metadata()?.is_file() {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, format!("{from} isn't a file")));
    }
    let mut bytes = vec![];
    file.read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn copy_readable(from: &str, to: &Path) -> std::io::Result<()> {
    fs::write(to, readable(&String::from_utf8_lossy(&read_file(from)?)))
}

const RULE: &str = "\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}";

pub fn kept_output(answers: &[(String, String)], outputs: &[(Value, String, Vec<u8>)]) -> (Vec<u8>, Vec<Value>) {
    let mut whole: Vec<u8> = Vec::new();
    let mut sections: Vec<Value> = Vec::new();
    if !answers.is_empty() {
        for (head, answer) in answers {
            whole.extend_from_slice(format!("{RULE} {head} {RULE}\n{answer}\n\n").as_bytes());
        }
        sections.push(json!({ "stage": null, "label": "answers", "kind": "answers", "from": 0, "to": whole.len() }));
    }
    for (about, head, bytes) in outputs {
        let from = whole.len();
        let body = match bytes.iter().rposition(|b| !matches!(b, b'\r' | b'\n')) {
            Some(end) => &bytes[..=end],
            None => &bytes[..0],
        };
        whole.extend_from_slice(format!("{RULE} {head} {RULE}\n").as_bytes());
        whole.extend_from_slice(body);
        whole.extend_from_slice(b"\x1b[0m\n\n");
        let mut section = about.clone();
        section["from"] = json!(from);
        section["to"] = json!(whole.len());
        sections.push(section);
    }
    (whole, sections)
}

pub fn asks_text(name: &str, said: &str, run: &str, task: &str) -> String {
    let told: Vec<String> = said.split("\n\n").map(str::trim_end).filter(|p| !p.trim().is_empty()).map(|p| if p.contains('\n') { format!("````text\n{p}\n````") } else { p.trim().to_string() }).collect();
    format!("# {name} needs you\n\n{}\n\n## Carrying on\n\n- **Resume** carries it on as it is. To answer it in words, run `kanna run resume {run} \"\u{2026}\"`.\n- **Take out** sends the task back to the Shelf, as `kanna task merge --cancel {task}` does.\n\nThe entries behind it wait until one of those.\n", told.join("\n\n"))
}

pub fn conflicted(worktree: &Path) -> Vec<String> {
    if git(worktree, &["rev-parse", "--quiet", "--verify", "MERGE_HEAD"]).is_err() {
        return vec![];
    }
    git(worktree, &["diff", "--name-only", "--diff-filter=U"]).unwrap_or_default().lines().map(String::from).collect()
}

pub fn merge_commit(repo: &Path, base: &str, head: &str, tested: &str) -> Option<String> {
    let line = git(repo, &["rev-list", "--first-parent", "--reverse", &format!("{base}..{tested}")]).ok()?;
    line.lines().find(|c| git(repo, &["merge-base", "--is-ancestor", head, c]).is_ok()).map(String::from)
}

pub fn needs_you(name: &str, task: &str, said: &str) -> String {
    format!("\"{name}\" waits in the merge queue for you, and the entries behind it wait too. {said}\n`kanna task merge --cancel {task}` takes it out of the queue instead.")
}

fn short(commit: &str) -> &str {
    &commit[..commit.len().min(8)]
}

pub fn worker_folder(repo: &Path) -> PathBuf {
    repo.join(tasks::WORKTREES).join(WORKER)
}

fn prepare_worker(repo: &Path, branch: &str, base: &str) -> Result<String, String> {
    tasks::exclude_worktrees(repo)?;
    let folder = worker_folder(repo);
    let real = |p: &Path| fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let listed = git(repo, &["worktree", "list", "--porcelain"]).unwrap_or_default();
    let registered = folder.join(".git").exists() && listed.lines().filter_map(|l| l.strip_prefix("worktree ")).any(|w| real(Path::new(w)) == real(&folder));
    let shown = folder.to_string_lossy().into_owned();
    if !registered {
        let _ = git(repo, &["worktree", "prune"]);
        if folder.exists() {
            return Err(format!("{shown} is there but isn't one of the repo's worktrees"));
        }
        git(repo, &["worktree", "add", "--detach", &shown, base])?;
        log!("kanna-daemon: {} has its merge queue's worktree now: {shown}", repo.display());
    }
    let _ = git(&folder, &["merge", "--abort"]);
    git(&folder, &["checkout", "-q", "-f", "-B", branch, base])?;
    git(&folder, &["clean", "-fdq"])?;
    Ok(shown)
}

const DEFAULT_PIPELINE: &str = include_str!("merge_queue/pipeline.kojo");

fn labels(text: &str) -> Value {
    kanna_pipe::parse(text).map_or(Value::Null, |p| Value::Object(p.stages.iter().filter_map(|s| Some((s.name.clone(), json!(s.label.clone()?)))).collect()))
}


pub fn readable(output: &str) -> String {
    let text = runs::plain(&output.replace("\r\n", "\n").replace('\r', "\u{1}"));
    let lines: Vec<&str> = text.lines().map(|line| line.rsplit('\u{1}').find(|part| !part.is_empty()).unwrap_or("")).collect();
    lines.join("\n") + "\n"
}

fn patch(doc: &mut Value, with: Value) {
    if !doc.is_object() {
        *doc = json!({});
    }
    let (Some(doc), Value::Object(with)) = (doc.as_object_mut(), with) else { return };
    for (key, value) in with {
        if value.is_null() {
            doc.remove(&key);
        } else {
            doc.insert(key, value);
        }
    }
}

fn same_folder(path: &str) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| PathBuf::from(path))
}

fn said(stage: &StageRow) -> &'static str {
    match stage.verdict.as_deref() {
        Some("pass") => "passed",
        Some("fail") => "failed",
        Some("interrupted") => "interrupted",
        Some("skipped") => "skipped",
        Some(_) => "ended",
        None => "paused",
    }
}

fn page(path: &Path, from: u64, limit: u64, most: u64) -> (String, u64) {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut file) = fs::File::open(path) else { return (String::new(), from) };
    let end = limit.min(from.saturating_add(most));
    let mut bytes = vec![0; (end - from) as usize];
    if file.seek(SeekFrom::Start(from)).is_err() || file.read_exact(&mut bytes).is_err() {
        return (String::new(), from);
    }
    if end < limit {
        if let Some(cut) = bytes.iter().rposition(|b| *b == b'\n') {
            bytes.truncate(cut + 1);
        }
    }
    let to = from + bytes.len() as u64;
    (String::from_utf8_lossy(&bytes).into_owned(), to)
}

fn row_value(row: &QueueRow) -> Value {
    json!({
        "id": row.id,
        "repo": row.repo,
        "task": row.task,
        "head": row.head,
        "state": row.state,
        "queuedAt": num(row.queued_at),
        "endedAt": row.ended_at.map_or(Value::Null, num),
        "run": opt(row.run.as_deref()),
        "doc": row.doc,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kanna_s_pipeline_merges_resolves_only_a_conflict_runs_merge_test_as_a_command_and_judges_only_a_failure() {
        assert_eq!(pipeline_from(None, None), None, "no merge.test and no pipeline: nothing to test with");
        assert_eq!(pipeline_from(None, Some(r#"{"version": 1, "tasks": {"timeout": 60}}"#)), None);
        let config = r#"{"version": 1, "merge": {"test": "sh test.sh"}, "tasks": {"timeout": 60}}"#;
        let (text, shown) = pipeline_from(None, Some(config)).unwrap();
        assert_eq!((text.as_str(), shown.as_str()), (DEFAULT_PIPELINE, "the default merge-queue.kojo"), "the default pipeline is a plain Kojo file, with nothing filled in");
        let pipeline = kanna_pipe::parse(&text).unwrap();
        assert_eq!(pipeline.start, "merge", "the merge is the pipeline's first stage");
        assert_eq!(labels(&text), json!({ "merge": "merging", "resolve": "resolving conflicts", "test": "testing", "judge": "judging a failure", "settle": "narrowing" }), "the pipeline names what each stage shows while it runs");
        let merge = pipeline.stage("merge").unwrap();
        assert!(matches!(&merge.kind, kanna_pipe::Kind::Run { command } if command == MERGE_COMMAND), "{text}");
        let resolve = pipeline.stage("resolve").unwrap();
        assert!(resolve.agent().is_some_and(|a| a.verdict && a.agent == kanna_pipe::REPO_AGENT), "{text}");
        assert_eq!((resolve.prompt(), resolve.within), (Some(RESOLVE_PROMPT), None));
        let test = pipeline.stage("test").unwrap();
        assert!(matches!(&test.kind, kanna_pipe::Kind::Run { command } if command == "sh -c \"$KANNA_MERGE_TEST\""), "{text}");
        assert_eq!(test.within, None, "the tests have no time limit");
        assert_eq!(runs::command_timeout(test.within), 0, "whatever tasks.timeout is");
        assert_eq!(runs::command_timeout(Some(Duration::from_secs(900))), 900, "a repo's own pipeline can still set within");
        let judge = pipeline.stage("judge").unwrap();
        assert!(judge.agent().is_some_and(|a| a.verdict && a.agent == kanna_pipe::REPO_AGENT), "{text}");
        assert_eq!((judge.prompt(), judge.within), (Some(PROMPT), None));
        assert_eq!(pipeline.max_sessions(&kanna_pipe::Sizes::new()), 54, "at most a resolver for each of 8 entries and a judge, for the first candidate and each of the loop's 5 more");
        let fresh = || runs::Doc { taken: vec![0; pipeline.arrows.len()], ..runs::Doc::default() };
        let to = |name: &str| runs::Next::Stage { name: name.into(), reset: false };
        let mut doc = fresh();
        assert_eq!(runs::decide(&pipeline, &mut doc, "merge", Some(kanna_pipe::Verdict::Pass), Some(vec![])), to("test"), "a clean merge goes straight to the tests, with no resolver");
        assert_eq!(runs::decide(&pipeline, &mut doc, "test", Some(kanna_pipe::Verdict::Pass), Some(vec![])), to("settle"), "a pass goes to settle with no agent");
        assert_eq!(runs::decide(&pipeline, &mut doc, "settle", Some(kanna_pipe::Verdict::Pass), None), runs::Next::Done, "and a settled batch is done");
        let mut doc = fresh();
        assert_eq!(runs::decide(&pipeline, &mut doc, "merge", Some(kanna_pipe::Verdict::Fail), Some(vec!["CONFLICT (content): Merge conflict in shared.txt".into()])), to("resolve"), "a conflict goes to the resolver");
        assert_eq!(runs::decide(&pipeline, &mut doc, "resolve", Some(kanna_pipe::Verdict::Pass), None), to("test"), "and its resolution is tested");
        let mut doc = fresh();
        runs::decide(&pipeline, &mut doc, "merge", Some(kanna_pipe::Verdict::Fail), None);
        assert_eq!(runs::decide(&pipeline, &mut doc, "resolve", Some(kanna_pipe::Verdict::Fail), None), runs::Next::Stuck, "a resolver that fails hands it back");
        let mut doc = fresh();
        runs::decide(&pipeline, &mut doc, "merge", Some(kanna_pipe::Verdict::Pass), None);
        assert_eq!(runs::decide(&pipeline, &mut doc, "test", Some(kanna_pipe::Verdict::Fail), Some(vec!["FAILED a".into()])), to("judge"));
        assert_eq!(runs::decide(&pipeline, &mut doc, "judge", Some(kanna_pipe::Verdict::Pass), None), to("settle"));
        let mut doc = fresh();
        runs::decide(&pipeline, &mut doc, "test", Some(kanna_pipe::Verdict::Fail), None);
        assert_eq!(runs::decide(&pipeline, &mut doc, "judge", Some(kanna_pipe::Verdict::Fail), None), to("settle"), "the judge's fail goes to settle too");
        assert_eq!(runs::decide(&pipeline, &mut doc, "settle", Some(kanna_pipe::Verdict::Fail), None), to("merge"), "an unsettled batch merges its next candidate");
        assert!(runs::ends_owned(true, Some("timed out")) && !runs::ends_owned(false, Some("timed out")) && !runs::ends_owned(true, None), "a queue run's stage that times out ends the entry, with no judge");
        assert!(pipeline_from(Some("check = run true\ncheck -[pass]-> done\n".into()), Some(config)).unwrap().0.starts_with("check = run true"), "the repo's own pipeline wins");
    }

    #[test]
    fn the_pipeline_is_the_merge_s_main_s_unless_the_branch_changes_it() {
        let dir = std::env::temp_dir().join(format!("kanna-merged-pipeline-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let sh = |script: &str| {
            let out = std::process::Command::new("/bin/sh").arg("-c").arg(script).current_dir(&dir).output().unwrap();
            assert!(out.status.success(), "{script}: {}", String::from_utf8_lossy(&out.stderr));
        };
        let p = PIPELINE_FILE;
        sh("git init -q -b main && git config user.name e && git config user.email e@e && echo x >x && git add . && git commit -q -m first");
        sh("git checkout -q -b old && echo old >old && git add . && git commit -q -m old");
        sh(&format!("git checkout -q -b adds main && mkdir -p .kanna/pipelines && echo 'mine = run true' >{p} && git add . && git commit -q -m adds"));
        sh("git checkout -q -b configures main && mkdir -p .kanna && echo '{\"merge\": {\"test\": \"sh t.sh\"}}' >.kanna/config.json && git add . && git commit -q -m configures");
        sh("git checkout -q main && git branch untested");
        sh(&format!("mkdir -p .kanna/pipelines .kanna/prompts && echo 'main = run true' >{p} && echo judge >.kanna/prompts/merge-judge.md && git add . && git commit -q -m pipeline"));
        sh(&format!("git checkout -q -b edits main && echo 'edited = run true' >{p} && git commit -q -am edits"));
        sh(&format!("git checkout -q -b drops main && git rm -q {p} && git commit -q -m drops && git checkout -q main"));
        let merging = |branch: &str| Merging::of(&dir, "main", &git(&dir, &["rev-parse", branch]).unwrap()).unwrap();

        let old = merging("old");
        assert!(old.has_tests(), "a branch made before main had its pipeline merges into a tree that has it");
        assert_eq!(old.pipeline().unwrap().0, "main = run true\n", "main's pipeline runs on it");
        assert_eq!(old.prompts().get("merge-judge").map(String::as_str), Some("judge\n"), "and main's prompts");
        assert_eq!(merging("edits").pipeline().unwrap().0, "edited = run true\n", "a branch that edits the pipeline runs its own");
        let adds = merging("adds");
        assert_eq!(adds.merged.conflicts, vec![p.to_string()], "it added one before main did");
        assert_eq!(adds.pipeline().unwrap().0, "mine = run true\n", "a pipeline that conflicts is the branch's, not one with markers in it");
        assert!(!merging("drops").has_tests(), "a branch that removes the pipeline leaves the merge with none");
        assert_eq!(merging("drops").pipeline(), None);
        assert!(merging("configures").has_tests(), "merge.test in the merge counts too");
        assert_eq!(merging("configures").merge_test().as_deref(), Some("sh t.sh"));

        sh("git checkout -q untested");
        let at = |branch: &str| git(&dir, &["rev-parse", branch]).unwrap();
        assert!(!Merging::of(&dir, &at("untested"), &at("old")).unwrap().has_tests(), "a repo without tests has none on either side");
        let checked = task_events::conflicts_all(&dir, &at("main"), &[at("old"), at("drops")]).unwrap();
        assert_eq!(checked.iter().map(|m| m.tests).collect::<Vec<_>>(), vec![true, false], "the background check sees the same");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn agent_in_a_pipeline_is_the_repo_s_tasks_agent() {
        let dir = std::env::temp_dir().join(format!("kanna-repo-agent-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let (repo, mine) = (dir.join("repo.json"), dir.join("mine.json"));
        fs::write(&repo, r#"{"version": 1, "tasks": {"agent": "codex"}}"#).unwrap();
        fs::write(&mine, r#"{"version": 1}"#).unwrap();
        assert_eq!(tasks::stage_agent_name(&[repo.clone(), mine.clone()], kanna_pipe::REPO_AGENT), "codex");
        assert_eq!(tasks::stage_agent_name(&[repo, mine.clone()], "claude"), "claude", "a named agent stays");
        fs::write(&mine, r#"{"version": 1, "tasks": {"agent": "my-wrapper --fast"}}"#).unwrap();
        assert_eq!(tasks::stage_agent_name(&[mine], kanna_pipe::REPO_AGENT), tasks::DEFAULT_AGENT, "a command isn't an agent a stage can name");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn this_machine_s_rows_show_their_live_terminal_and_origin_and_others_as_recorded() {
        let mut view = json!({ "groups": [
            { "here": true, "rows": [{ "id": "queue-1", "machine": "mbp", "state": "testing", "terminal": null, "offOrigin": true }] },
            { "here": false, "rows": [{ "id": "queue-2", "machine": "studio", "state": "testing", "terminal": "term-3" }] }],
            "recent": [{ "id": "queue-3", "state": "landed", "offOrigin": true }] });
        let here = [json!({ "id": "queue-1", "state": "testing", "terminal": "term-9", "offOrigin": false }), json!({ "id": "queue-2", "terminal": "term-1" }), json!({ "id": "queue-3", "state": "landed", "offOrigin": false })];
        overlay_live(&mut view, &here);
        assert_eq!(view["groups"][0]["rows"][0], json!({ "id": "queue-1", "machine": "mbp", "state": "testing", "terminal": "term-9", "offOrigin": false }));
        assert_eq!(view["groups"][1]["rows"][0]["terminal"], "term-3");
        assert_eq!(view["recent"][0]["offOrigin"], false);
    }

    #[test]
    fn the_default_pipeline_takes_a_batch_of_8_and_settles_a_failure_by_halves() {
        let pipeline = kanna_pipe::parse(DEFAULT_PIPELINE).unwrap();
        let prompts = BTreeMap::from([(PROMPT.to_string(), String::new()), (RESOLVE_PROMPT.to_string(), String::new())]);
        let context = kanna_pipe::Context { prompts, name: Some(PIPELINE.to_string()), ..kanna_pipe::Context::default() };
        assert_eq!(pipeline.check(&context), Ok(()));
        assert_eq!(pipeline.batch.as_ref().map(|b| b.size), Some(8));
        assert!(pipeline.settle().is_some_and(|s| matches!(s.kind, kanna_pipe::Kind::Settle { halves: true })));
        assert_eq!(pipeline.stages.iter().filter(|s| s.each_entry).map(|s| s.name.as_str()).collect::<Vec<_>>(), ["merge", "resolve"]);
        let ours = kanna_pipe::parse(include_str!("../../../.kanna/pipelines/merge-queue.kojo")).unwrap();
        let landing = ours.lands.as_ref().map(|l| l.on.clone()).into_iter().collect();
        assert_eq!(ours.check(&kanna_pipe::Context { machines: landing, ..context }), Ok(()), "this repo's own merge-queue.kojo");
    }

    #[test]
    fn any_merge_test_runs_whole_as_the_test_stage_s_command() {
        let pipeline = kanna_pipe::parse(DEFAULT_PIPELINE).unwrap();
        let Some(kanna_pipe::Kind::Run { command }) = pipeline.stage("test").map(|s| s.kind.clone()) else { panic!("no test stage") };
        let dir = std::env::temp_dir().join(format!("kanna-merge-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let merge_test = "echo a # not a comment to the pipeline\necho 'b within 5m' on mini";
        let out = std::process::Command::new("sh").args(["-c", &command]).current_dir(&dir).env(TEST_VAR, merge_test).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout), "a\nb within 5m on mini\n");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_judge_s_prompt_names_main_the_merge_and_how_to_run_a_long_command() {
        let tested = Tested { name: "Add a", branch: "add-a", main: "main", base: "0123456789abcdef", head: "fedcba9876543210", queue_branch: "queue/task-1-1" };
        let said = judge_prompt(&tested);
        assert!(said.contains("merged onto main at 01234567, as this worktree's HEAD. The pipeline ran the repo's tests on it and they failed."), "{said}");
        assert!(said.contains("the resolution is part of the branch: a failure it causes is the branch's"), "{said}");
        assert!(said.contains("under \"Feedback from test\" below"), "{said}");
        assert!(said.contains("`git checkout -q --detach 01234567`, and `git checkout -q -f queue/task-1-1` to come back"), "{said}");
        assert!(said.contains("    \"$KANNA_CLI\" run command 'COMMAND'\n") && said.contains("Don't end your turn to wait for it."), "{said}");
        assert!(!said.contains("in the background and wait"), "{said}");
        let pipeline = kanna_pipe::parse(DEFAULT_PIPELINE).unwrap();
        let feedback = runs::Feedback { stage: "test".into(), text: "FAILED a".into(), full: "/w/.kanna/tmp/stage-1.log".into() };
        let whole = runs::prompt(pipeline.stage("judge").unwrap(), &said, "Merge branch 'add-a': Add a", None, Some(&feedback), &BTreeMap::new(), ".kanna/tmp/answer-2.md");
        assert!(whole.contains("# Feedback from test\n\nFAILED a\n\nAll of its output is in `/w/.kanna/tmp/stage-1.log`.\n"), "{whole}");
    }

    #[test]
    fn the_resolver_s_prompt_says_to_learn_both_sides_resolve_only_the_conflicts_commit_and_fail_rather_than_guess() {
        let tested = Tested { name: "Add a", branch: "add-a", main: "main", base: "0123456789abcdef", head: "fedcba9876543210", queue_branch: "queue/task-1-1" };
        let said = resolve_prompt(&tested);
        assert!(said.contains("\"Add a\" (the branch add-a, at fedcba98) is being merged onto main at 01234567, in this worktree, the queue's own, on queue/task-1-1."), "{said}");
        assert!(said.contains("`git log --format='%h %s%n%n%b' 01234567..fedcba98 -- FILE`"), "the branch's log: {said}");
        assert!(said.contains("`git log --format='%h %s%n%n%b' fedcba98..01234567 -- FILE`"), "main's commits on the file: {said}");
        assert!(said.contains("Resolve only the conflicted files, keeping both sides' intent") && said.contains("`git commit --no-edit --cleanup=strip`") && said.contains("Change nothing else"), "{said}");
        assert!(said.contains("Fail rather than guess") && said.contains("aren't confident"), "{said}");
        assert!(said.contains("under \"Feedback from merge\" below"), "{said}");
    }

    #[test]
    fn kanna_s_merge_stage_merges_the_entry_s_head_with_its_message_and_leaves_a_conflict_mid_merge() {
        let dir = scratch("merge-stage");
        let repo = dir.join("repo");
        fs::create_dir_all(&repo).unwrap();
        let repo = fs::canonicalize(&repo).unwrap();
        let g = |args: &[&str]| git(&repo, args).unwrap();
        g(&["init", "-q", "-b", "main"]);
        g(&["config", "user.email", "e@e"]);
        g(&["config", "user.name", "e"]);
        fs::write(repo.join("shared.txt"), "one\n").unwrap();
        g(&["add", "-A"]);
        g(&["commit", "-qm", "first"]);
        g(&["checkout", "-qb", "clean"]);
        fs::write(repo.join("c.txt"), "c\n").unwrap();
        g(&["add", "-A"]);
        g(&["commit", "-qm", "c"]);
        let clean = g(&["rev-parse", "HEAD"]);
        g(&["checkout", "-qb", "clash", "main"]);
        fs::write(repo.join("shared.txt"), "branch\n").unwrap();
        g(&["commit", "-qam", "branch"]);
        let clash = g(&["rev-parse", "HEAD"]);
        g(&["checkout", "-q", "main"]);
        fs::write(repo.join("shared.txt"), "main\n").unwrap();
        g(&["commit", "-qam", "main"]);
        let base = g(&["rev-parse", "HEAD"]);
        let stage = |head: &str| {
            let worker = prepare_worker(&repo, "queue/t-1", &base).unwrap();
            let status = std::process::Command::new("sh").args(["-c", MERGE_COMMAND]).current_dir(&worker).env(HEAD_VAR, head).env(MESSAGE_VAR, "Merge branch 'x': it's \"x\"").status().unwrap();
            (PathBuf::from(worker), status.success())
        };
        let (worker, passed) = stage(&clean);
        assert!(passed && conflicted(&worker).is_empty());
        let tested = git(&worker, &["rev-parse", "HEAD"]).unwrap();
        assert_eq!(git(&worker, &["log", "-1", "--format=%s"]).unwrap(), "Merge branch 'x': it's \"x\"");
        assert_eq!(merge_commit(&repo, &base, &clean, &tested).as_deref(), Some(tested.as_str()));
        let (worker, passed) = stage(&clash);
        assert!(!passed, "a conflict fails the stage");
        assert_eq!(conflicted(&worker), vec!["shared.txt".to_string()], "and leaves the worktree mid-merge for the next stage");
        fs::write(worker.join("shared.txt"), "main\nbranch\n").unwrap();
        git(&worker, &["commit", "-qam", "resolved"]).unwrap();
        git(&worker, &["commit", "-q", "--allow-empty", "-m", "after"]).unwrap();
        let tested = git(&worker, &["rev-parse", "HEAD"]).unwrap();
        let merge = merge_commit(&repo, &base, &clash, &tested).unwrap();
        assert_eq!(git(&worker, &["log", "-1", "--format=%s", &merge]).unwrap(), "resolved", "the merge commit holds the resolution, ahead of what came after it");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_kept_log_reads_as_the_terminal_showed_it() {
        let output = "Running: sh test.sh\r\n\r\n\x1b[32m   Compiling\x1b[0m a\r\n    Building [=>  ] 1/3\r    Building [==> ] 2/3\r\x1b[K    Finished\r\ntest a ... ok\r\n";
        assert_eq!(readable(output), "Running: sh test.sh\n\n   Compiling a\n    Finished\ntest a ... ok\n");
    }

    #[test]
    fn a_kept_output_is_the_answers_then_each_stage_as_it_came() {
        let rule = "\u{2500}".repeat(8);
        let answers = [("judging a failure \u{b7} failed".to_string(), "2 tests fail, one the branch's.".to_string())];
        let outputs = [(json!({ "stage": "test" }), "testing \u{b7} failed".to_string(), b"test a ... \x1b[31mFAILED\x1b[0m\r\n".to_vec()), (json!({ "stage": "judge" }), "judging a failure \u{b7} failed".to_string(), b"judge reads\n\n".to_vec())];
        let (kept, sections) = kept_output(&answers, &outputs);
        let kept = String::from_utf8(kept).unwrap();
        assert_eq!(kept, format!("{rule} judging a failure \u{b7} failed {rule}\n2 tests fail, one the branch's.\n\n{rule} testing \u{b7} failed {rule}\ntest a ... \x1b[31mFAILED\x1b[0m\x1b[0m\n\n{rule} judging a failure \u{b7} failed {rule}\njudge reads\x1b[0m\n\n"));
        let at = |n: usize, key: &str| sections[n][key].as_u64().unwrap() as usize;
        assert_eq!(sections[0]["kind"], "answers");
        assert!(kept[at(1, "from")..at(1, "to")].starts_with(&format!("{rule} testing")));
        assert_eq!(&kept[at(2, "from")..at(2, "to")], format!("{rule} judging a failure \u{b7} failed {rule}\njudge reads\x1b[0m\n\n"));
        assert_eq!(at(2, "to"), kept.len());
    }

    #[test]
    fn a_paused_entry_s_doc_keeps_the_screen_as_it_was() {
        let doc = asks_text("Add a", "judge's turn ended, so the run is paused. Its screen ended:\n\n\u{25cf} Started it\n  in the background\n\n`kanna run resume run-1 \"\u{2026}\"` carries it on with your answer.", "run-1", "task-1");
        assert!(doc.starts_with("# Add a needs you\n\njudge's turn ended, so the run is paused. Its screen ended:\n\n````text\n\u{25cf} Started it\n  in the background\n````\n\n`kanna run resume run-1"), "{doc}");
        assert!(doc.contains("## Carrying on\n\n- **Resume** carries it on as it is.") && doc.contains("`kanna task merge --cancel task-1`"), "{doc}");
    }

    #[test]
    fn a_paused_entry_s_news_says_what_happened_and_both_ways_out() {
        let said = needs_you("Add a", "task-1", "judge's turn ended without it reporting it was done or what it needs. `kanna run resume run-1 \"…\"` carries it on with your answer.");
        assert_eq!(said, "\"Add a\" waits in the merge queue for you, and the entries behind it wait too. judge's turn ended without it reporting it was done or what it needs. `kanna run resume run-1 \"…\"` carries it on with your answer.\n`kanna task merge --cancel task-1` takes it out of the queue instead.");
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("kanna-queue-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_queue_tests_every_entry_in_one_worktree_that_keeps_its_build() {
        let dir = scratch("worker");
        let repo = dir.join("repo");
        fs::create_dir_all(&repo).unwrap();
        let repo = fs::canonicalize(&repo).unwrap();
        let g = |args: &[&str]| git(&repo, args).unwrap();
        g(&["init", "-q", "-b", "main"]);
        g(&["config", "user.email", "e@e"]);
        g(&["config", "user.name", "e"]);
        fs::write(repo.join(".gitignore"), "target/\n").unwrap();
        fs::write(repo.join("a.txt"), "a\n").unwrap();
        g(&["add", "-A"]);
        g(&["commit", "-qm", "first"]);
        let first = g(&["rev-parse", "HEAD"]);
        let worker = prepare_worker(&repo, "queue/task-1-1", &first).unwrap();
        assert_eq!(PathBuf::from(&worker), worker_folder(&repo));
        fs::create_dir_all(Path::new(&worker).join("target")).unwrap();
        fs::write(Path::new(&worker).join("target/built"), "").unwrap();
        fs::write(Path::new(&worker).join("left-over.txt"), "").unwrap();
        fs::write(repo.join("a.txt"), "b\n").unwrap();
        g(&["commit", "-qam", "second"]);
        let second = g(&["rev-parse", "HEAD"]);
        assert_eq!(prepare_worker(&repo, "queue/task-2-1", &second).unwrap(), worker, "the next entry gets the same worktree");
        assert!(Path::new(&worker).join("target/built").exists(), "its build folder stays warm");
        assert!(!Path::new(&worker).join("left-over.txt").exists(), "what the last entry left untracked is gone");
        assert_eq!(git(Path::new(&worker), &["rev-parse", "HEAD"]).unwrap(), second);
        assert_eq!(git(Path::new(&worker), &["branch", "--show-current"]).unwrap(), "queue/task-2-1");
        let _ = fs::remove_dir_all(&dir);
    }

    fn judging(name: &str, own: bool) -> (Rc<Queue>, PathBuf) {
        let dir = scratch(name);
        let repo = dir.join("repo");
        fs::create_dir_all(repo.join(".kanna")).unwrap();
        fs::write(repo.join(".kanna/config.json"), r#"{"version": 1, "merge": {"test": "cargo test"}}"#).unwrap();
        fs::create_dir_all(dir.join("state")).unwrap();
        let db = Rc::new(Db::open(&dir.join("state")).unwrap());
        let queue = Rc::new(Queue::open(db, Weak::new(), Weak::new()));
        let row = QueueRow { id: "queue-1".into(), repo: repo.to_string_lossy().into_owned(), task: "task-1".into(), head: "h".into(), state: "testing".into(), queued_at: 1.0, ended_at: None, run: Some("run-1".into()), doc: json!({ "own": own, "base": "base0", "merge": "merge0", "name": "A", "main": "main", "branch": "a", "stage": "test", "needs": "judge stopped without reporting", "told": "x", "labels": labels(DEFAULT_PIPELINE) }) };
        queue.db.put_queued(&row).unwrap();
        let run = crate::db::RunRow { id: "run-1".into(), task: "task-1".into(), repo: row.repo.clone(), pipeline: PIPELINE.into(), revision_hash: "r".into(), branch: "queue/task-1-1".into(), state: "stopped".into(), started_at: 1.0, ended_at: Some(2.0), outcome: Some("failed".into()), doc: json!({}) };
        queue.db.put_run(&run, None).unwrap();
        queue.live.borrow_mut().push(row);
        (queue, dir)
    }

    fn clash(queue: &Queue) -> PathBuf {
        let repo = PathBuf::from(&state(queue).repo);
        let g = |args: &[&str]| git(&repo, args).unwrap();
        g(&["init", "-q", "-b", "main"]);
        g(&["config", "user.email", "e@e"]);
        g(&["config", "user.name", "e"]);
        fs::write(repo.join("shared.txt"), "one\n").unwrap();
        g(&["add", "shared.txt"]);
        g(&["commit", "-qm", "first"]);
        g(&["checkout", "-qb", "clash"]);
        fs::write(repo.join("shared.txt"), "branch\n").unwrap();
        g(&["commit", "-qam", "branch"]);
        g(&["checkout", "-q", "main"]);
        fs::write(repo.join("shared.txt"), "main\n").unwrap();
        g(&["commit", "-qam", "main"]);
        let mut row = state(queue);
        row.head = g(&["rev-parse", "clash"]);
        patch(&mut row.doc, json!({ "base": g(&["rev-parse", "main"]) }));
        queue.save(&row);
        repo
    }

    fn visited(queue: &Queue, stage: &str, kind: &str, verdict: &str, doc: Value) {
        let row = crate::db::StageRow { id: 0, run: "run-1".into(), stage: stage.into(), visit: 1, instance: None, kind: kind.into(), agent: (kind == "agent").then(|| "claude".into()), machine: "here".into(), started_at: 1.0, ended_at: Some(2.0), verdict: Some(verdict.into()), session: None, terminal: None, worktree: None, branch: None, doc };
        queue.db.put_stage(&row).unwrap();
    }

    fn state(queue: &Queue) -> QueueRow {
        queue.db.queued(false).unwrap().into_iter().find(|q| q.id == "queue-1").unwrap()
    }

    #[test]
    fn an_ended_entry_keeps_every_stage_s_whole_output_in_order_with_the_answers_first_paged() {
        let (queue, dir) = judging("whole-output", false);
        let repo = PathBuf::from(&state(&queue).repo);
        git(&repo, &["init", "-q", "-b", "main"]).unwrap();
        let tests: String = std::iter::once("running tests\n".to_string()).chain((0..12_000).map(|n| format!("test noise_{n} ... ok\n"))).chain(std::iter::once("test broken_thing ... FAILED\n".to_string())).collect();
        let (merged, tested, judged) = (dir.join("stage-1.log"), dir.join("stage-2.log"), dir.join("stage-3.out"));
        fs::write(&merged, "Merge made by the 'ort' strategy.\r\n").unwrap();
        fs::write(&tested, &tests).unwrap();
        fs::write(&judged, "judge: reading the log\njudge: broken_thing fails alone\n").unwrap();
        visited(&queue, "merge", "run", "pass", json!({ "log": merged }));
        visited(&queue, "test", "run", "fail", json!({ "log": tested, "feedback": "test broken_thing ... FAILED" }));
        visited(&queue, "judge", "agent", "fail", json!({ "answer": "broken_thing fails: the branch broke it", "output": judged }));
        queue.run_ended("run-1", Err("judge failed".into()));
        let first = queue.log(&json!({ "queue": "queue-1" })).unwrap();
        let sections: Vec<String> = first["sections"].as_array().unwrap().iter().map(|s| format!("{}:{}", s["label"].as_str().unwrap_or("-"), s["verdict"].as_str().unwrap_or("-"))).collect();
        assert_eq!(sections, ["answers:-", "merging:pass", "testing:fail", "judging a failure:fail"]);
        let rule = "\u{2500}".repeat(8);
        assert!(first["text"].as_str().unwrap().starts_with(&format!("{rule} judging a failure \u{b7} failed {rule}\nbroken_thing fails: the branch broke it\n\n{rule} merging \u{b7} passed {rule}\nMerge made by the 'ort' strategy.\x1b[0m\n\n{rule} testing \u{b7} failed {rule}\nrunning tests\ntest noise_0 ... ok\n")), "{}", &first["text"].as_str().unwrap()[..300]);
        assert_eq!(first["more"], true);
        let size = first["size"].as_u64().unwrap();
        assert!(size > PAGE, "{size}");
        let mut whole = String::new();
        let mut at = 0;
        while at < size {
            let page = queue.log(&json!({ "queue": "queue-1", "from": at })).unwrap();
            let text = page["text"].as_str().unwrap();
            assert!(text.ends_with('\n'));
            whole.push_str(text);
            at = page["to"].as_u64().unwrap();
        }
        assert_eq!(whole, fs::read_to_string(state(&queue).doc["kept"].as_str().unwrap()).unwrap());
        assert!(whole.contains(tests.trim_end()), "the tests' log whole, from its first line");
        let judge = queue.log(&json!({ "queue": "queue-1", "stage": "judge" })).unwrap();
        assert_eq!(judge["text"].as_str().unwrap(), format!("{rule} judging a failure \u{b7} failed {rule}\njudge: reading the log\njudge: broken_thing fails alone\x1b[0m\n\n"));
        assert_eq!(judge["more"], false);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_running_entry_keeps_the_stages_that_ended_and_not_the_one_at_work() {
        let (queue, dir) = judging("running-output", false);
        let repo = PathBuf::from(&state(&queue).repo);
        git(&repo, &["init", "-q", "-b", "main"]).unwrap();
        let tested = dir.join("stage-1.log");
        fs::write(&tested, "running tests\ntest broken_thing ... FAILED\n").unwrap();
        visited(&queue, "test", "run", "fail", json!({ "log": tested }));
        let judging = crate::db::StageRow { id: 0, run: "run-1".into(), stage: "judge".into(), visit: 1, instance: None, kind: "agent".into(), agent: Some("claude".into()), machine: "here".into(), started_at: 3.0, ended_at: None, verdict: None, session: None, terminal: Some("term-9".into()), worktree: None, branch: None, doc: json!({}) };
        queue.db.put_stage(&judging).unwrap();
        let mut row = state(&queue);
        assert!(queue.write_output(&mut row));
        assert!(!queue.write_output(&mut row), "nothing new ended");
        queue.save(&row);
        let log = queue.log(&json!({ "queue": "queue-1" })).unwrap();
        let rule = "\u{2500}".repeat(8);
        assert_eq!(log["text"].as_str().unwrap(), format!("{rule} testing \u{b7} failed {rule}\nrunning tests\ntest broken_thing ... FAILED\x1b[0m\n\n"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_run_s_time_to_land_is_how_long_the_queue_took_to_move_main_not_zero() {
        let (queue, dir) = judging("time-to-land", false);
        let repo = PathBuf::from(&state(&queue).repo);
        let started = crate::stats::now() - 1500.0;
        let then = format!("@{} +0000", started as i64);
        let g = |args: &[&str]| {
            let out = std::process::Command::new("git").current_dir(&repo).args(["-c", "user.email=e@e", "-c", "user.name=e"]).args(args).env("GIT_AUTHOR_DATE", &then).env("GIT_COMMITTER_DATE", &then).output().unwrap();
            assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        };
        g(&["init", "-q", "-b", "main"]);
        g(&["commit", "-q", "--allow-empty", "-m", "first"]);
        let base = g(&["rev-parse", "HEAD"]);
        g(&["checkout", "-qb", "a"]);
        g(&["commit", "-q", "--allow-empty", "-m", "work"]);
        let head = g(&["rev-parse", "HEAD"]);
        g(&["checkout", "-qb", "queue/task-1-1", "main"]);
        g(&["merge", "-q", "--no-ff", "-m", "Merge branch 'a': A", "a"]);
        let merge = g(&["rev-parse", "HEAD"]);
        g(&["checkout", "-q", "main"]);
        queue.db.run(&format!("update runs set started_at = {started}, ended_at = {}, state = 'done', outcome = 'handed back' where id = 'run-1'", started + 1400.0));
        let mut row = state(&queue);
        row.state = "landing".into();
        row.head = head;
        patch(&mut row.doc, json!({ "base": base, "tested": merge, "merge": merge }));
        queue.save(&row);
        queue.land("queue-1");
        let landed = state(&queue);
        assert_eq!(landed.state, "landed", "{:?}", landed.doc);
        let run = queue.db.runs(None).unwrap().remove(0);
        assert_eq!((&run.doc["landing"], &run.doc["landedBy"], run.doc["landedAt"].as_f64()), (&json!(merge), &json!("queue"), landed.ended_at));
        let took = crate::pipelines::numbers(&run, &[], &[], 1, crate::stats::now()).to_land.unwrap();
        assert!((1500.0..1560.0).contains(&took), "the merge commit was written as the run started, and main moved 1500s later: {took}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn tests_that_pass_land_it_with_no_judge_and_no_note() {
        let (queue, dir) = judging("passes", false);
        visited(&queue, "test", "run", "pass", json!({ "feedback": "test result: ok." }));
        queue.run_ended("run-1", Ok("merge0".into()));
        let landed = state(&queue);
        assert_eq!(landed.state, "landing", "{:?}", landed.doc);
        assert_eq!(landed.doc["tested"], "merge0");
        assert_eq!((landed.doc.get("result"), &landed.doc["answers"], &landed.doc["resolved"]), (None, &json!([]), &json!(false)));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failure_the_judge_says_isn_t_the_branch_s_lands_it_with_the_note() {
        let (queue, dir) = judging("not-the-branch", false);
        let note = "1 test fails, not the branch's: known_broken\nknown_broken fails on main at base0 too.";
        visited(&queue, "test", "run", "fail", json!({ "feedback": "test known_broken ... FAILED" }));
        visited(&queue, "judge", "agent", "pass", json!({ "answer": note }));
        queue.run_ended("run-1", Ok("merge0".into()));
        let landed = state(&queue);
        assert_eq!(landed.state, "landing", "{:?}", landed.doc);
        assert_eq!(landed.doc["tested"], "merge0");
        assert_eq!(landed.doc.get("result"), None);
        assert_eq!(landed.doc["answers"], json!([{ "stage": "judge", "label": "judging a failure", "verdict": "pass", "answer": note }]));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failure_the_judge_blames_on_the_branch_refuses_it_with_the_reason() {
        let (queue, dir) = judging("the-branch", false);
        let note = "broken_thing fails: the branch removed its fixture\nbroken_thing passes on main and fails here, alone too.";
        visited(&queue, "test", "run", "fail", json!({ "feedback": "test broken_thing ... FAILED" }));
        visited(&queue, "judge", "agent", "fail", json!({ "answer": note, "feedback": note }));
        queue.run_ended("run-1", Err("judge failed".into()));
        let failed = state(&queue);
        assert_eq!(failed.state, "failed");
        assert_eq!(failed.doc["why"], "broken_thing fails: the branch removed its fixture");
        assert_eq!(failed.doc["result"], json!({ "verdict": "fail", "note": note, "stage": "judge", "label": "judging a failure" }));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_resolver_that_fails_hands_it_back_with_its_reason() {
        let (queue, dir) = judging("unresolved", false);
        let note = "shared.txt: main removed the line the branch changes\nmain dropped `one`; the branch rewrote it. Both can't hold.";
        visited(&queue, "merge", "run", "fail", json!({ "feedback": "CONFLICT (content): Merge conflict in shared.txt\nAutomatic merge failed; fix conflicts and then commit the result." }));
        visited(&queue, "resolve", "agent", "fail", json!({ "answer": note }));
        queue.run_ended("run-1", Err("resolve failed".into()));
        let failed = state(&queue);
        assert_eq!(failed.state, "failed");
        assert_eq!(failed.doc["why"], "shared.txt: main removed the line the branch changes");
        assert_eq!(failed.doc["result"], json!({ "verdict": "fail", "note": note, "stage": "resolve", "label": "resolving conflicts" }));
        assert_eq!(failed.doc["answers"].as_array().map(Vec::len), Some(1), "no judge ran");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_resolution_that_passes_the_tests_lands_and_is_kept() {
        let (queue, dir) = judging("resolved", false);
        clash(&queue);
        visited(&queue, "merge", "run", "fail", json!({ "feedback": "CONFLICT (content): Merge conflict in shared.txt" }));
        visited(&queue, "resolve", "agent", "pass", json!({ "answer": "resolved shared.txt: kept both lines" }));
        visited(&queue, "test", "run", "pass", json!({ "feedback": "test result: ok." }));
        queue.run_ended("run-1", Ok("merge0".into()));
        let landed = state(&queue);
        assert_eq!(landed.state, "landing", "{:?}", landed.doc);
        assert_eq!(landed.doc["resolved"], json!(true), "git says the branch and main conflict, and it landed");
        assert_eq!(landed.doc["conflicts"], json!(["shared.txt"]));
        assert_eq!(landed.doc["answers"], json!([{ "stage": "resolve", "label": "resolving conflicts", "verdict": "pass", "answer": "resolved shared.txt: kept both lines" }]));
        assert_eq!(landed.doc.get("result"), None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_repo_s_pipeline_that_fails_on_a_conflict_fails_the_entry_naming_the_files() {
        let (queue, dir) = judging("fails-on-conflict", true);
        let repo = clash(&queue);
        assert!(git(&repo, &["merge", "--no-ff", "clash"]).is_err());
        let mut row = state(&queue);
        patch(&mut row.doc, json!({ "worker": repo.to_string_lossy() }));
        queue.save(&row);
        visited(&queue, "merge", "run", "fail", json!({ "feedback": "CONFLICT (content): Merge conflict in shared.txt" }));
        queue.run_ended("run-1", Err("merge failed".into()));
        let failed = state(&queue);
        assert_eq!((failed.state.as_str(), failed.doc["why"].as_str()), ("failed", Some("it conflicts with main in shared.txt")));
        assert!(conflicted(&repo).is_empty(), "the queue lets go of the half-done merge");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_stage_of_a_repo_s_own_pipeline_that_runs_out_of_time_fails_the_entry_as_timed_out() {
        let (queue, dir) = judging("timed-out", true);
        visited(&queue, "check", "run", "fail", json!({ "feedback": "timed out\ntest slow_thing has been running for over 60 seconds", "note": "timed out" }));
        queue.run_ended("run-1", Err("check timed out".into()));
        let failed = state(&queue);
        assert_eq!(failed.doc["why"], "check timed out");
        assert_eq!(failed.doc["feedback"], "test slow_thing has been running for over 60 seconds");
        assert_eq!(failed.doc.get("result"), None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_judge_that_exits_without_a_verdict_fails_the_entry_with_why() {
        let (queue, dir) = judging("no-verdict", false);
        visited(&queue, "test", "run", "fail", json!({ "feedback": "test broken_thing ... FAILED" }));
        visited(&queue, "judge", "agent", "stopped", json!({}));
        queue.run_ended("run-1", Err("judge's agent exited without reporting it was done".into()));
        let failed = state(&queue);
        assert_eq!((failed.state.as_str(), failed.doc["why"].as_str()), ("failed", Some("judge's agent exited without reporting it was done")));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_repo_s_own_pipeline_fails_on_its_stage_with_the_stage_s_lines() {
        let (queue, dir) = judging("own", true);
        visited(&queue, "check", "run", "fail", json!({ "feedback": "FAILED: broken is here" }));
        queue.run_ended("run-1", Err("check failed".into()));
        let failed = state(&queue);
        assert_eq!((failed.state.as_str(), failed.doc["why"].as_str()), ("failed", Some("check failed")));
        assert_eq!(failed.doc["feedback"], "FAILED: broken is here");
        assert_eq!(failed.doc.get("result"), None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn places_read_as_ordinals() {
        let said: Vec<String> = [1, 2, 3, 4, 11, 12, 13, 21, 22, 101].iter().map(|n| ordinal(*n)).collect();
        assert_eq!(said, ["1st", "2nd", "3rd", "4th", "11th", "12th", "13th", "21st", "22nd", "101st"]);
    }
}
