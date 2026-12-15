use crate::db::{Db, PhoneItem};
use kanna_detect::questions::{self, Agent, Answer, Dialog, Outcome, Step};
use kanna_detect::Status;
use kanna_mux::json::{json, num, Value};
use kanna_mux::{CoreHandle, KmuxError};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const KIND: &str = "dialog";

const KEY_GAP: Duration = Duration::from_millis(200);

const LOOKS: [Duration; 2] = [Duration::ZERO, Duration::from_secs(2)];

const SETTLES: [Duration; 3] = [Duration::ZERO, Duration::from_secs(1), Duration::from_secs(3)];

const RECORDED: Duration = Duration::from_secs(10);

const POLL: Duration = Duration::from_millis(500);

struct Open {
    thread: String,
    seq: i64,
    dialog: Dialog,
    file: PathBuf,
}

type Find = Box<dyn Fn(&str) -> Option<(String, PathBuf)>>;

pub struct Questions {
    db: Rc<Db>,
    core: CoreHandle,
    pub find: RefCell<Option<Find>>,
    pub heed: RefCell<Option<Box<dyn Fn(&str)>>>,
    pub changed: RefCell<Option<Box<dyn Fn(&str, &PhoneItem)>>>,
    open: RefCell<HashMap<String, Open>>,
    looking: RefCell<HashSet<String>>,
}

fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

fn read(file: &PathBuf) -> Option<String> {
    crate::tasks::tail(file)
}

pub fn shown(answers: &[Answer]) -> Vec<Vec<String>> {
    answers.iter().map(Answer::shown).collect()
}

fn same(a: &[Vec<String>], b: &[Vec<String>]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.len() == y.len() && x.iter().all(|s| y.contains(s)))
}

pub fn is_open(doc: &Value) -> bool {
    matches!(doc["state"].as_str(), Some("open" | "touched" | "sending"))
}

impl Questions {
    pub fn new(db: Rc<Db>, core: CoreHandle) -> Rc<Questions> {
        Rc::new(Questions { db, core, find: RefCell::default(), heed: RefCell::default(), changed: RefCell::default(), open: RefCell::default(), looking: RefCell::default() })
    }

    fn tell(&self, thread: &str, item: &PhoneItem) {
        if let Some(changed) = self.changed.borrow().as_ref() {
            changed(thread, item);
        }
    }

    fn update(&self, thread: &str, seq: i64, change: impl FnOnce(&mut Value)) -> Option<PhoneItem> {
        let mut item = self.db.phone_item(thread, seq).ok().flatten()?;
        change(&mut item.doc);
        if let Err(error) = self.db.set_phone_doc(thread, seq, &item.doc) {
            log!("kanna-daemon: couldn't keep the question's state in {thread}: {error}");
            return None;
        }
        self.tell(thread, &item);
        Some(item)
    }

    pub fn asking(&self, thread: &str) -> bool {
        self.open.borrow().values().any(|o| o.thread == thread)
    }

    pub fn status(self: &Rc<Self>, pane: &str, thread: Option<String>, status: Option<Status>, ended: bool) {
        if status == Some(Status::NeedsYou) && !ended {
            if let Some(thread) = thread {
                self.look(pane, thread);
            }
        } else if self.open.borrow().contains_key(pane) {
            self.settle(pane, ended);
        }
    }

    fn look(self: &Rc<Self>, pane: &str, thread: String) {
        if !self.looking.borrow_mut().insert(pane.to_string()) {
            return;
        }
        let Some((program, file)) = self.find.borrow().as_ref().and_then(|find| find(pane)) else {
            self.looking.borrow_mut().remove(pane);
            return;
        };
        let Some(agent) = Agent::of(&program) else {
            self.looking.borrow_mut().remove(pane);
            return;
        };
        let (this, pane) = (Rc::downgrade(self), pane.to_string());
        crate::runtime::spawn("an agent's question", async move {
            for pause in LOOKS {
                tokio::time::sleep(pause).await;
                let reading = file.clone();
                let found = crate::runtime::off_loop(move || read(&reading).and_then(|lines| questions::pending(agent, &lines))).await.flatten();
                let Some(this) = this.upgrade() else { return };
                if let Some(dialog) = found {
                    this.opened(&pane, &thread, dialog, file.clone());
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
            Some(item) => item.seq,
            None => {
                let mut doc = questions::value(&dialog);
                doc["pane"] = json!(pane);
                doc["state"] = json!("open");
                match self.db.put_phone_item(thread, KIND, None, None, &doc) {
                    Ok(item) => {
                        self.tell(thread, &item);
                        item.seq
                    }
                    Err(error) => return log!("kanna-daemon: couldn't keep the question {pane} asks: {error}"),
                }
            }
        };
        log!("kanna-daemon: {pane} asks {} question(s) in its terminal; the phone can answer them", dialog.questions.len());
        self.open.borrow_mut().insert(pane.to_string(), Open { thread: thread.to_string(), seq, dialog, file });
        if let Some(heed) = self.heed.borrow().as_ref() {
            heed(pane);
        }
    }

    fn settle(self: &Rc<Self>, pane: &str, ended: bool) {
        let Some((file, dialog)) = self.open.borrow().get(pane).map(|o| (o.file.clone(), o.dialog.clone())) else { return };
        let (this, pane) = (Rc::downgrade(self), pane.to_string());
        crate::runtime::spawn("a question's outcome", async move {
            for pause in SETTLES {
                tokio::time::sleep(pause).await;
                let (reading, asked) = (file.clone(), dialog.clone());
                let outcome = crate::runtime::off_loop(move || read(&reading).and_then(|lines| questions::outcome(&lines, &asked))).await.flatten();
                let Some(this) = this.upgrade() else { return };
                if let Some(outcome) = outcome {
                    return this.finish(&pane, &dialog.call, outcome);
                }
            }
            if let Some(this) = this.upgrade().filter(|_| ended) {
                this.gone(&pane, &dialog.call);
            }
        });
    }

    fn take(&self, pane: &str, call: &str) -> Option<Open> {
        let mut open = self.open.borrow_mut();
        open.get(pane).filter(|o| o.dialog.call == call)?;
        open.remove(pane)
    }

    fn finish(&self, pane: &str, call: &str, outcome: Outcome) {
        let Some(open) = self.take(pane, call) else { return };
        self.update(&open.thread, open.seq, |doc| {
            let sent: Option<Vec<Vec<String>>> = (doc["state"] == "sending").then(|| serde_json::from_value(doc["sent"].clone()).ok()).flatten();
            match outcome {
                Outcome::Answered(answers) => {
                    doc["state"] = json!("answered");
                    doc["by"] = json!(if sent.is_some_and(|sent| same(&sent, &answers)) { "phone" } else { "mac" });
                    doc["answers"] = json!(answers);
                }
                Outcome::Declined => {
                    doc["state"] = json!("declined");
                    doc["by"] = json!("mac");
                }
            }
            doc["ended"] = num(now());
        });
    }

    fn gone(&self, pane: &str, call: &str) {
        let Some(open) = self.take(pane, call) else { return };
        self.update(&open.thread, open.seq, |doc| {
            doc["state"] = json!("gone");
            doc["ended"] = num(now());
        });
    }

    pub fn typed(&self, pane: &str) {
        let Some((thread, seq)) = self.open.borrow().get(pane).map(|o| (o.thread.clone(), o.seq)) else { return };
        let touched = self.db.phone_item(&thread, seq).ok().flatten().is_some_and(|i| i.doc["state"] == "open");
        if touched {
            log!("kanna-daemon: someone typed in {pane} while it asks, so the phone can't answer it");
            self.update(&thread, seq, |doc| doc["state"] = json!("touched"));
        }
    }

    pub fn answer(self: &Rc<Self>, thread: &str, seq: i64, client: &str, answers: &Value) -> Result<PhoneItem, KmuxError> {
        let item = self.db.phone_item(thread, seq).ok().flatten().filter(|i| i.kind == KIND).ok_or_else(|| KmuxError::new("bad_request", "no such question"))?;
        if item.doc["client"].as_str() == Some(client) {
            return Ok(item);
        }
        match item.doc["state"].as_str() {
            Some("open") => {}
            Some("touched") => return Err(KmuxError::new("touched", "someone has started answering it in the terminal")),
            Some("gone") => return Err(KmuxError::new("gone", "it isn't asked any more")),
            _ => return Err(KmuxError::new("answered", "it was answered already")),
        }
        let call = item.doc["call"].as_str().unwrap_or_default().to_string();
        let found = self.open.borrow().iter().find(|(_, o)| o.thread == thread && o.seq == seq && o.dialog.call == call).map(|(pane, o)| (pane.clone(), o.dialog.clone(), o.file.clone()));
        let Some((pane, dialog, file)) = found else { return Err(KmuxError::new("gone", "it isn't asked any more")) };
        let answers: Vec<Answer> = answers.as_array().ok_or_else(|| KmuxError::new("bad_request", "answers is a list, one per question"))?.iter().map(Answer::of).collect();
        let steps = questions::keys(&dialog, &answers).map_err(|why| KmuxError::new("bad_request", why))?;
        if read(&file).and_then(|lines| questions::pending(dialog.agent, &lines)).is_none_or(|d| d.call != call) {
            self.settle(&pane, false);
            return Err(KmuxError::new("answered", "it was answered already"));
        }
        let sent = shown(&answers);
        let item = self.update(thread, seq, |doc| {
            doc["state"] = json!("sending");
            doc["client"] = json!(client);
            doc["sent"] = json!(sent);
        });
        log!("kanna-daemon: the phone answers {pane}'s question with {} key(s)", steps.len());
        self.press(pane, call, dialog, file, steps);
        item.ok_or_else(|| KmuxError::new("failed", "couldn't keep the answer"))
    }

    fn press(self: &Rc<Self>, pane: String, call: String, dialog: Dialog, file: PathBuf, steps: Vec<Step>) {
        let this: Weak<Questions> = Rc::downgrade(self);
        let core = self.core.clone();
        crate::runtime::spawn("answering a question", async move {
            let mut sent = vec![];
            for step in &steps {
                tokio::time::sleep(KEY_GAP).await;
                let request = match step {
                    Step::Key(key) => json!({ "cmd": "send-key", "args": { "pane": pane, "keys": [key] } }),
                    Step::Paste(text) => json!({ "cmd": "send", "args": { "pane": pane, "text": text, "enter": false } }),
                };
                let (done, reply) = tokio::sync::oneshot::channel();
                core.handle(request, move |reply| {
                    let _ = done.send(reply);
                });
                let failed = reply.await.ok().and_then(|reply| crate::tasks::failed(&reply));
                sent.push(match step {
                    Step::Key(key) => key.clone(),
                    Step::Paste(text) => format!("[{} chars]", text.chars().count()),
                });
                if let Some(error) = failed {
                    log!("kanna-daemon: couldn't answer {pane}'s question: {}", error.message);
                    break;
                }
            }
            let mut waited = Duration::ZERO;
            while waited < RECORDED {
                tokio::time::sleep(POLL).await;
                waited += POLL;
                let (reading, asked) = (file.clone(), dialog.clone());
                let outcome = crate::runtime::off_loop(move || read(&reading).and_then(|lines| questions::outcome(&lines, &asked))).await.flatten();
                let Some(this) = this.upgrade() else { return };
                if let Some(outcome) = outcome {
                    return this.finish(&pane, &call, outcome);
                }
            }
            let Some(this) = this.upgrade() else { return };
            log!("kanna-daemon: {pane} recorded no answer {}s after the phone's keys: {}", RECORDED.as_secs(), sent.join(" "));
            if let Some(open) = this.take(&pane, &call) {
                this.update(&open.thread, open.seq, |doc| doc["state"] = json!("failed"));
            }
        });
    }
}

pub fn waits_on_question(db: &Db, thread: &str) -> bool {
    db.phone_items(thread, 0).unwrap_or_default().iter().rev().find(|i| i.kind == KIND).is_some_and(|i| is_open(&i.doc))
}
