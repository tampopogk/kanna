use crate::db::{Db, PhoneItem};
use kanna_detect::questions::{self, Agent, Answer, Dialog, Outcome, Step};
use kanna_mux::json::{json, num, Value};
use kanna_mux::{CoreHandle, KmuxError};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const KIND: &str = "dialog";

const KEY_GAP: Duration = Duration::from_millis(200);

const LONE_REVIEW: Duration = Duration::from_secs(1);

const LOOKS: [Duration; 2] = [Duration::ZERO, Duration::from_secs(2)];

const SETTLES: [Duration; 3] = [Duration::ZERO, Duration::from_secs(1), Duration::from_secs(2)];

const RECORDED: Duration = Duration::from_secs(10);

const POLL: Duration = Duration::from_millis(250);

const RECOVER: Duration = Duration::from_secs(5);

struct Open {
    thread: String,
    seq: i64,
    dialog: Dialog,
    file: PathBuf,
    sending: bool,
    typed: bool,
}

type Find = Box<dyn Fn(&str) -> Option<(String, PathBuf)>>;
type Hook<T> = RefCell<Option<Box<T>>>;

pub struct Questions {
    db: Rc<Db>,
    core: CoreHandle,
    pub find: RefCell<Option<Find>>,
    pub asks_now: Hook<dyn Fn(&str) -> bool>,
    pub heed: Hook<dyn Fn(&str)>,
    pub changed: Hook<dyn Fn(&str, &PhoneItem)>,
    pub stopped: Hook<dyn Fn(&str, &str) -> bool>,
    pub answered: Hook<dyn Fn(&str)>,
    open: RefCell<HashMap<String, Open>>,
    looking: RefCell<HashSet<String>>,
    settling: RefCell<HashSet<String>>,
}

fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

fn same(a: &[Vec<String>], b: &[Vec<String>]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.len() == y.len() && x.iter().all(|s| y.contains(s)))
}

fn refused(state: Option<&str>) -> KmuxError {
    match state {
        Some("touched" | "failed") => KmuxError::new("touched", "someone has started answering it in the terminal: finish it there"),
        Some("gone") | None => KmuxError::new("gone", "it isn't asked any more"),
        _ => KmuxError::new("answered", "it was answered already"),
    }
}

fn in_words(dialog: &Dialog, answers: &[Vec<String>]) -> String {
    let lines = dialog.questions.iter().zip(answers).map(|(q, a)| format!("- {} {}", q.question, a.join(", ")));
    std::iter::once("My answers to your questions:".to_string()).chain(lines).collect::<Vec<_>>().join("\n")
}

async fn outcome_in(file: &PathBuf, dialog: &Dialog) -> Option<Outcome> {
    let (file, dialog) = (file.clone(), dialog.clone());
    crate::runtime::off_loop(move || crate::tasks::tail(&file).and_then(|lines| questions::outcome(&lines, &dialog))).await.flatten()
}

pub fn waits(db: &Db, thread: &str) -> bool {
    db.phone_dialog(thread).ok().flatten().is_some_and(|i| matches!(i.doc["state"].as_str(), Some("open" | "touched" | "sending" | "failed" | "stopped")))
}

impl Questions {
    pub fn new(db: Rc<Db>, core: CoreHandle) -> Rc<Questions> {
        Rc::new(Questions { db, core, find: RefCell::default(), asks_now: RefCell::default(), heed: RefCell::default(), changed: RefCell::default(), stopped: RefCell::default(), answered: RefCell::default(), open: RefCell::default(), looking: RefCell::default(), settling: RefCell::default() })
    }

    fn asks(&self, pane: &str) -> bool {
        self.asks_now.borrow().as_ref().is_some_and(|asks| asks(pane))
    }

    fn was_stopped(&self, pane: &str, thread: &str) -> bool {
        self.stopped.borrow().as_ref().is_some_and(|stopped| stopped(pane, thread))
    }

    fn update(&self, thread: &str, seq: i64, change: impl FnOnce(&mut Value)) -> Option<PhoneItem> {
        let mut item = self.db.phone_item(thread, seq).ok().flatten()?;
        change(&mut item.doc);
        if let Err(error) = self.db.set_phone_doc(thread, seq, &item.doc) {
            log!("kanna-daemon: couldn't keep the question's state in {thread}: {error}");
            return None;
        }
        if let Some(changed) = self.changed.borrow().as_ref() {
            changed(thread, &item);
        }
        Some(item)
    }

    pub fn asking(&self, thread: &str) -> bool {
        self.open.borrow().values().any(|o| o.thread == thread)
    }

    pub fn status(self: &Rc<Self>, pane: &str, thread: Option<String>, status: Option<&str>) {
        match (status, thread) {
            (Some("needs-you"), Some(thread)) if self.asks(pane) => self.look(pane, thread),
            (Some("working"), Some(thread)) if !self.was_stopped(pane, &thread) => {
                let left = self.db.phone_dialog(&thread).ok().flatten().filter(|i| i.doc["state"] == "stopped");
                if let Some(item) = left {
                    self.update(&thread, item.seq, |doc| doc["state"] = json!("gone"));
                }
                self.settle(pane);
            }
            _ => self.settle(pane),
        }
    }

    pub fn tick(self: &Rc<Self>) {
        let left: Vec<String> = self.open.borrow().iter().filter(|(_, o)| !o.sending).map(|(pane, _)| pane.clone()).filter(|pane| !self.asks(pane)).collect();
        for pane in left {
            self.settle(&pane);
        }
    }

    pub fn recover(self: &Rc<Self>) {
        let this = Rc::downgrade(self);
        crate::runtime::spawn("questions from before a restart", async move {
            tokio::time::sleep(RECOVER).await;
            let Some(found) = this.upgrade().map(|this| this.db.phone_dialogs().unwrap_or_default()) else { return };
            for (thread, item) in found {
                let (Some(dialog), Some(pane), Some(file)) = (questions::from_value(&item.doc), item.doc["pane"].as_str().map(String::from), item.doc["file"].as_str().map(PathBuf::from)) else { continue };
                let outcome = outcome_in(&file, &dialog).await;
                let Some(this) = this.upgrade() else { return };
                if this.open.borrow().contains_key(&pane) {
                    continue;
                }
                match outcome {
                    None if this.asks(&pane) => this.look(&pane, thread),
                    outcome => this.ended(&pane, &thread, item.seq, outcome),
                }
            }
        });
    }

    fn look(self: &Rc<Self>, pane: &str, thread: String) {
        if !self.looking.borrow_mut().insert(pane.to_string()) {
            return;
        }
        let found = self.find.borrow().as_ref().and_then(|find| find(pane)).and_then(|(program, file)| Some((Agent::of(&program)?, file)));
        let Some((agent, file)) = found else {
            self.looking.borrow_mut().remove(pane);
            return;
        };
        let (this, pane) = (Rc::downgrade(self), pane.to_string());
        crate::runtime::spawn("an agent's question", async move {
            for pause in LOOKS {
                tokio::time::sleep(pause).await;
                let Some(stopping) = this.upgrade().map(|this| this.was_stopped(&pane, &thread)) else { return };
                let reading = file.clone();
                let read = move || {
                    let lines = crate::tasks::tail(&reading)?;
                    if stopping { questions::unanswered(agent, &lines) } else { questions::pending(agent, &lines) }
                };
                let dialog = crate::runtime::off_loop(read).await.flatten();
                let Some(this) = this.upgrade() else { return };
                if let Some(dialog) = dialog {
                    this.opened(&pane, &thread, dialog, file);
                    break;
                }
            }
            if let Some(this) = this.upgrade() {
                this.looking.borrow_mut().remove(&pane);
            }
        });
    }

    fn opened(&self, pane: &str, thread: &str, dialog: Dialog, file: PathBuf) {
        if self.open.borrow().get(pane).is_some_and(|o| o.dialog.call == dialog.call) {
            return;
        }
        let kept = self.db.phone_items(thread, 0).unwrap_or_default().into_iter().rev().find(|i| i.kind == KIND && i.doc["call"].as_str() == Some(dialog.call.as_str()));
        let seq = match kept {
            Some(item) => {
                match item.doc["state"].as_str() {
                    Some("sending") => {
                        self.update(thread, item.seq, |doc| doc["state"] = json!("failed"));
                    }
                    Some("open" | "touched" | "failed") => {}
                    Some("stopped" | "gone") => {
                        self.update(thread, item.seq, |doc| {
                            doc["state"] = json!("open");
                            doc["pane"] = json!(pane);
                            doc["file"] = json!(file);
                            doc["ended"] = Value::Null;
                        });
                    }
                    _ => return,
                }
                item.seq
            }
            None => {
                let mut doc = questions::value(&dialog);
                doc["pane"] = json!(pane);
                doc["file"] = json!(file);
                doc["state"] = json!("open");
                match self.db.put_phone_item(thread, KIND, None, None, &doc) {
                    Ok(item) => {
                        if let Some(changed) = self.changed.borrow().as_ref() {
                            changed(thread, &item);
                        }
                        item.seq
                    }
                    Err(error) => return log!("kanna-daemon: couldn't keep the question {pane} asks: {error}"),
                }
            }
        };
        log!("kanna-daemon: {pane} asks {} question(s) in its terminal, shown on the phone", dialog.questions.len());
        self.open.borrow_mut().insert(pane.to_string(), Open { thread: thread.to_string(), seq, dialog, file, sending: false, typed: false });
        if let Some(heed) = self.heed.borrow().as_ref() {
            heed(pane);
        }
    }

    fn settle(self: &Rc<Self>, pane: &str) {
        let Some((file, dialog)) = self.open.borrow().get(pane).filter(|o| !o.sending).map(|o| (o.file.clone(), o.dialog.clone())) else { return };
        if !self.settling.borrow_mut().insert(pane.to_string()) {
            return;
        }
        let (this, pane) = (Rc::downgrade(self), pane.to_string());
        crate::runtime::spawn("a question's outcome", async move {
            let mut outcome = None;
            for pause in SETTLES {
                tokio::time::sleep(pause).await;
                outcome = outcome_in(&file, &dialog).await;
                if outcome.is_some() {
                    break;
                }
            }
            let Some(this) = this.upgrade() else { return };
            this.settling.borrow_mut().remove(&pane);
            if outcome.is_some() || !this.asks(&pane) {
                this.close(&pane, &dialog.call, outcome);
            }
        });
    }

    fn close(&self, pane: &str, call: &str, outcome: Option<Outcome>) {
        let open = {
            let mut open = self.open.borrow_mut();
            match open.get(pane).is_some_and(|o| o.dialog.call == call) {
                true => open.remove(pane),
                false => None,
            }
        };
        if let Some(open) = open {
            self.ended(pane, &open.thread, open.seq, outcome);
        }
    }

    fn ended(&self, pane: &str, thread: &str, seq: i64, outcome: Option<Outcome>) {
        let stopped = self.was_stopped(pane, thread);
        self.update(thread, seq, |doc| {
            match outcome {
                Some(Outcome::Answered(answers)) => {
                    let sent: Option<Vec<Vec<String>>> = serde_json::from_value(doc["sent"].clone()).ok();
                    doc["state"] = json!("answered");
                    doc["by"] = json!(if sent.is_some_and(|sent| same(&sent, &answers)) { "phone" } else { "mac" });
                    doc["answers"] = json!(answers);
                }
                _ if stopped => doc["state"] = json!("stopped"),
                Some(Outcome::Declined) => {
                    doc["state"] = json!("declined");
                    doc["by"] = json!("mac");
                }
                None => doc["state"] = json!("gone"),
            }
            doc["ended"] = num(now());
        });
    }

    pub fn typed(&self, pane: &str) {
        let Some((thread, seq, sending)) = self.open.borrow_mut().get_mut(pane).map(|o| {
            o.typed = true;
            (o.thread.clone(), o.seq, o.sending)
        }) else {
            return;
        };
        log!("kanna-daemon: someone typed in {pane} while it asks, so the phone can't answer it");
        if !sending {
            self.update(&thread, seq, |doc| doc["state"] = json!("touched"));
        }
    }

    pub fn answer(self: &Rc<Self>, thread: &str, seq: i64, client: &str, answers: &Value) -> Result<PhoneItem, KmuxError> {
        let item = self.db.phone_item(thread, seq).ok().flatten().filter(|i| i.kind == KIND).ok_or_else(|| KmuxError::new("bad_request", "no such question"))?;
        if item.doc["client"].as_str() == Some(client) {
            return Ok(item);
        }
        let dialog = questions::from_value(&item.doc).ok_or_else(|| KmuxError::new("failed", "the question can't be read"))?;
        let answers: Vec<Answer> = answers.as_array().ok_or_else(|| KmuxError::new("bad_request", "answers is a list, one per question"))?.iter().map(Answer::of).collect();
        let steps = questions::keys(&dialog, &answers).map_err(|why| KmuxError::new("bad_request", why))?;
        let sent: Vec<Vec<String>> = answers.iter().map(Answer::shown).collect();
        let state = item.doc["state"].as_str();
        if state == Some("stopped") {
            return self.answer_stopped(thread, seq, client, &dialog, sent);
        }
        if state != Some("open") {
            return Err(refused(state));
        }
        let pane = self.open.borrow().iter().find(|(_, o)| o.thread == thread && o.seq == seq && !o.typed && !o.sending).map(|(pane, o)| (pane.clone(), o.file.clone()));
        let Some((pane, file)) = pane.filter(|(pane, _)| self.asks(pane)) else { return Err(refused(None)) };
        if crate::tasks::tail(&file).and_then(|lines| questions::pending(dialog.agent, &lines)).is_none_or(|d| d.call != dialog.call) {
            self.settle(&pane);
            return Err(refused(Some("answered")));
        }
        let item = self.update(thread, seq, |doc| {
            doc["state"] = json!("sending");
            doc["client"] = json!(client);
            doc["sent"] = json!(sent);
        });
        let item = item.ok_or_else(|| KmuxError::new("failed", "couldn't keep the answer"))?;
        if let Some(open) = self.open.borrow_mut().get_mut(&pane) {
            open.sending = true;
        }
        log!("kanna-daemon: the phone answers {pane}'s question with {} key(s)", steps.len());
        self.press(pane, dialog, file, steps);
        Ok(item)
    }

    fn answer_stopped(self: &Rc<Self>, thread: &str, seq: i64, client: &str, dialog: &Dialog, sent: Vec<Vec<String>>) -> Result<PhoneItem, KmuxError> {
        let text = in_words(dialog, &sent);
        let item = self.update(thread, seq, |doc| {
            doc["state"] = json!("answered");
            doc["by"] = json!("phone");
            doc["client"] = json!(client);
            doc["answers"] = json!(sent);
            doc["ended"] = num(now());
        });
        let (this, thread) = (Rc::downgrade(self), thread.to_string());
        self.core.handle(json!({ "cmd": "tasks", "args": { "action": "send", "to": thread, "text": text, "id": client, "from_phone": true } }), move |reply| {
            let Some(this) = this.upgrade() else { return };
            let Some(error) = crate::tasks::failed(&reply) else {
                if let Some(answered) = this.answered.borrow().as_ref() {
                    answered(&thread);
                }
                return;
            };
            log!("kanna-daemon: the phone's answers couldn't be left for {thread}: {}", error.message);
            this.update(&thread, seq, |doc| {
                doc["state"] = json!("stopped");
                doc["client"] = Value::Null;
            });
        });
        item.ok_or_else(|| KmuxError::new("failed", "couldn't keep the answer"))
    }

    fn interrupted(&self, pane: &str, call: &str) -> bool {
        !self.asks(pane) || self.open.borrow().get(pane).is_none_or(|o| o.typed || o.dialog.call != call)
    }

    fn press(self: &Rc<Self>, pane: String, dialog: Dialog, file: PathBuf, steps: Vec<Step>) {
        let (this, core) = (Rc::downgrade(self), self.core.clone());
        crate::runtime::spawn("answering a question", async move {
            let mut pressed: Vec<String> = vec![];
            for (at, step) in steps.iter().enumerate() {
                let review = dialog.questions.len() == 1 && at > 0 && at + 1 == steps.len();
                tokio::time::sleep(if review { LONE_REVIEW } else { KEY_GAP }).await;
                let (reading, agent, call) = (file.clone(), dialog.agent, dialog.call.clone());
                let pending = crate::runtime::off_loop(move || crate::tasks::tail(&reading).and_then(|lines| questions::pending(agent, &lines)).is_some_and(|d| d.call == call)).await.unwrap_or(false);
                if !pending || this.upgrade().is_none_or(|this| this.interrupted(&pane, &dialog.call)) {
                    log!("kanna-daemon: {pane}'s question changed under the phone's answer, so the rest of its keys stay unsent");
                    break;
                }
                let (request, shown) = match step {
                    Step::Key(key) => (json!({ "cmd": "send-key", "args": { "pane": pane, "keys": [key] } }), key.clone()),
                    Step::Paste(text) => (json!({ "cmd": "send", "args": { "pane": pane, "text": text, "enter": false } }), format!("[{} characters]", text.chars().count())),
                };
                let (done, reply) = tokio::sync::oneshot::channel();
                core.handle(request, move |reply| {
                    let _ = done.send(reply);
                });
                if let Some(error) = reply.await.ok().and_then(|reply| crate::tasks::failed(&reply)) {
                    log!("kanna-daemon: couldn't answer {pane}'s question: {}", error.message);
                    break;
                }
                pressed.push(shown);
            }
            let mut waited = Duration::ZERO;
            let mut outcome = None;
            while outcome.is_none() && waited < RECORDED {
                tokio::time::sleep(POLL).await;
                waited += POLL;
                outcome = outcome_in(&file, &dialog).await;
            }
            let Some(this) = this.upgrade() else { return };
            if let Some(open) = this.open.borrow_mut().get_mut(&pane).filter(|o| o.dialog.call == dialog.call) {
                open.sending = false;
            }
            if outcome.is_some() || !this.asks(&pane) {
                return this.close(&pane, &dialog.call, outcome);
            }
            log!("kanna-daemon: {pane} recorded no answer {}s after the phone's keys: {}", RECORDED.as_secs(), pressed.join(" "));
            let asked = this.open.borrow().get(&pane).filter(|o| o.dialog.call == dialog.call).map(|o| (o.thread.clone(), o.seq, o.typed));
            if let Some((thread, seq, typed)) = asked {
                this.update(&thread, seq, |doc| doc["state"] = json!(if typed { "touched" } else { "failed" }));
            }
        });
    }
}
