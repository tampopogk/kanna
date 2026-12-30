use crate::Event;
use kanna_mux::json::{string, Map, Value};
use kanna_mux::{CoreHandle, KmuxError};
use notify::{RecursiveMode, Watcher};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

const QUIET: Duration = Duration::from_millis(200);

pub const PIECE_BYTES: usize = 256 << 10;

#[derive(Debug, PartialEq)]
pub struct Loaded {
    pub head: Value,
    pub pieces: Vec<String>,
    pub digest: String,
}

impl Loaded {
    pub fn pack(diff: &kanna_diff::Diff) -> Loaded {
        let mut head = kanna_diff::Diff { files: vec![], ..diff.clone() }.to_json();
        head["added"] = json!(diff.files.iter().map(|f| f.added as u64).sum::<u64>());
        head["removed"] = json!(diff.files.iter().map(|f| f.removed as u64).sum::<u64>());
        let mut hash = Sha256::new();
        hash.update(kanna_mux::json::encode(&head).as_bytes());
        let mut pieces = vec![];
        let mut piece = String::from("[");
        for file in &diff.files {
            let encoded = kanna_mux::json::encode(&file.to_json());
            if piece.len() > 1 && piece.len() + encoded.len() + 2 > PIECE_BYTES {
                piece.push(']');
                pieces.push(std::mem::replace(&mut piece, String::from("[")));
            }
            if piece.len() > 1 {
                piece.push(',');
            }
            piece.push_str(&encoded);
        }
        if piece.len() > 1 {
            piece.push(']');
            pieces.push(piece);
        }
        for piece in &pieces {
            hash.update([0]);
            hash.update(piece.as_bytes());
        }
        let digest = hash.finalize().iter().take(12).map(|b| format!("{b:02x}")).collect();
        Loaded { head, pieces, digest }
    }

    pub fn lines(&self, content: &str, serial: u64) -> Vec<Vec<u8>> {
        let mut head = self.head.clone();
        head["digest"] = json!(self.digest);
        let first = json!({ "cmd": "diff", "args": { "content": content, "serial": serial, "updating": false, "diff": head, "pieces": self.pieces.len() } });
        let mut lines = vec![kanna_mux::json::encode(&first).into_bytes()];
        let quoted = kanna_mux::json::encode(&json!(content));
        for (index, piece) in self.pieces.iter().enumerate() {
            lines.push(format!("{{\"cmd\":\"diff.piece\",\"args\":{{\"content\":{quoted},\"serial\":{serial},\"index\":{index},\"files\":{piece}}}}}").into_bytes());
        }
        for line in &mut lines {
            line.push(b'\n');
        }
        lines
    }
}

pub struct Note {
    pub content: String,
    pub serial: u64,
    pub updating: bool,
    pub diff: Option<Rc<Loaded>>,
}

enum Control {
    Show(HashSet<String>),
    Changed(Vec<PathBuf>),
    Stop,
}

struct Watch {
    folder: String,
    args: Vec<String>,
    control: Sender<Control>,
    views: HashMap<String, HashSet<String>>,
    has: HashMap<String, String>,
    show: HashSet<String>,
    diff: Option<Rc<Loaded>>,
    serial: u64,
    updating: bool,
}

impl Watch {
    fn reply(&self, id: &str) -> Map {
        let mut out = Map::new();
        out.insert("content".into(), json!(id));
        out.insert("serial".into(), json!(self.serial));
        out.insert("updating".into(), json!(self.updating));
        out.insert("digest".into(), self.diff.as_ref().map_or(Value::Null, |d| json!(d.digest)));
        out
    }

    fn note(&self, id: &str) -> Note {
        Note { content: id.into(), serial: self.serial, updating: self.updating, diff: self.diff.clone() }
    }
}

pub struct Diffs {
    events: crate::runtime::Events,
    watches: RefCell<HashMap<String, Watch>>,
    pub on_diff: RefCell<Option<Box<dyn Fn(&[String], &Note)>>>,
}

pub fn diff_id(folder: &str, args: &[String]) -> String {
    let mut hash = Sha256::new();
    hash.update(folder.as_bytes());
    for arg in args {
        hash.update([0]);
        hash.update(arg.as_bytes());
    }
    let digest = hash.finalize();
    format!("diff-{}", digest.iter().take(4).map(|b| format!("{b:02x}")).collect::<String>())
}

impl Diffs {
    pub fn new(events: crate::runtime::Events) -> Diffs {
        Diffs { events, watches: RefCell::new(HashMap::new()), on_diff: RefCell::new(None) }
    }

    pub fn install(self: &Rc<Self>, core: &CoreHandle) {
        let diffs = Rc::downgrade(self);
        core.add_command(
            "diffs",
            Rc::new(move |_, responder| {
                let Some(diffs) = diffs.upgrade() else { return responder.reply(Err(KmuxError::new("app_gone", "the daemon is stopping"))) };
                let mut out = Map::new();
                out.insert("diffs".into(), diffs.list());
                responder.reply(Ok(out))
            }),
        );
    }

    fn list(&self) -> Value {
        let watches = self.watches.borrow();
        let mut ids: Vec<&String> = watches.keys().collect();
        ids.sort();
        Value::Array(
            ids.into_iter()
                .map(|id| {
                    let watch = &watches[id];
                    let mut views: Vec<&String> = watch.views.keys().collect();
                    views.sort();
                    json!({ "id": id, "folder": watch.folder, "args": watch.args, "views": views, "serial": watch.serial })
                })
                .collect(),
        )
    }

    pub fn subscribe(&self, view: &str, args: &Value) -> Result<Map, KmuxError> {
        let folder = string(args, "path").filter(|f| !f.is_empty()).ok_or_else(|| KmuxError::new("bad_request", "a diff needs the folder it's in (path)"))?;
        let git_args = match args.get("args") {
            None | Some(Value::Null) => vec![],
            Some(Value::Array(list)) => list.iter().map(|a| a.as_str().map(String::from).ok_or_else(|| KmuxError::new("bad_request", "a diff's args are strings"))).collect::<Result<_, _>>()?,
            Some(_) => return Err(KmuxError::new("bad_request", "a diff's args are a list")),
        };
        let id = diff_id(folder, &git_args);
        let have = string(args, "have").map(String::from);
        if !self.watches.borrow().get(&id).is_some_and(|w| w.views.contains_key(view)) {
            self.unsubscribe(view);
        }
        let mut watches = self.watches.borrow_mut();
        let watch = watches.entry(id.clone()).or_insert_with(|| self.start(&id, folder, &git_args));
        watch.views.entry(view.to_string()).or_default();
        match have {
            Some(have) => watch.has.insert(view.to_string(), have),
            None => watch.has.remove(view),
        };
        Ok(watch.reply(&id))
    }

    fn start(&self, id: &str, folder: &str, args: &[String]) -> Watch {
        let (control, inbox) = mpsc::channel();
        let events = self.events.clone();
        let changes = control.clone();
        let (thread_id, thread_folder, thread_args) = (id.to_string(), folder.to_string(), args.to_vec());
        let _ = std::thread::Builder::new().name(format!("kanna.{id}")).spawn(move || work(thread_id, thread_folder, thread_args, inbox, changes, events));
        Watch { folder: folder.into(), args: args.to_vec(), control, views: HashMap::new(), has: HashMap::new(), show: HashSet::new(), diff: None, serial: 0, updating: true }
    }

    pub fn resend(&self, view: &str) -> Option<Note> {
        let mut watches = self.watches.borrow_mut();
        let (id, watch) = watches.iter_mut().find(|(_, w)| w.views.contains_key(view))?;
        let digest = watch.diff.as_ref()?.digest.clone();
        if watch.has.get(view) == Some(&digest) {
            return None;
        }
        watch.has.insert(view.to_string(), digest);
        Some(watch.note(id))
    }

    pub fn show(&self, view: &str, show: &Value) {
        let show: HashSet<String> = show.as_array().map_or(HashSet::new(), |list| list.iter().filter_map(Value::as_str).map(String::from).collect());
        let mut watches = self.watches.borrow_mut();
        let Some(watch) = watches.values_mut().find(|w| w.views.contains_key(view)) else { return };
        watch.views.insert(view.to_string(), show);
        Self::reshow(watch);
    }

    fn reshow(watch: &mut Watch) {
        let union: HashSet<String> = watch.views.values().flatten().cloned().collect();
        if union != watch.show {
            watch.show = union.clone();
            watch.updating = true;
            let _ = watch.control.send(Control::Show(union));
        }
    }

    pub fn unsubscribe(&self, view: &str) {
        self.leave(|v| v == view);
    }

    pub fn leave(&self, gone: impl Fn(&str) -> bool) {
        let mut watches = self.watches.borrow_mut();
        for watch in watches.values_mut() {
            let before = watch.views.len();
            watch.views.retain(|v, _| !gone(v));
            watch.has.retain(|v, _| !gone(v));
            if watch.views.len() != before && !watch.views.is_empty() {
                Self::reshow(watch);
            }
        }
        watches.retain(|_, watch| {
            let keep = !watch.views.is_empty();
            if !keep {
                let _ = watch.control.send(Control::Stop);
            }
            keep
        });
    }

    fn tell(&self, id: &str, note: Note) {
        let views: Vec<String> = self.watches.borrow().get(id).map_or(vec![], |w| w.views.keys().cloned().collect());
        self.tell_to(&views, note);
    }

    fn tell_to(&self, views: &[String], note: Note) {
        if views.is_empty() {
            return;
        }
        if let Some(on_diff) = self.on_diff.borrow().as_ref() {
            on_diff(views, &note);
        }
    }

    pub fn updating(&self, id: &str) {
        let Some(()) = self.watches.borrow_mut().get_mut(id).map(|watch| watch.updating = true) else { return };
        self.tell(id, Note { content: id.into(), serial: 0, updating: true, diff: None });
    }

    pub fn loaded(&self, id: &str, diff: Loaded) {
        let (stays, moves, note) = {
            let mut watches = self.watches.borrow_mut();
            let Some(watch) = watches.get_mut(id) else { return };
            watch.updating = false;
            let digest = diff.digest.clone();
            if !watch.diff.as_ref().is_some_and(|d| d.digest == digest) {
                watch.serial += 1;
                watch.diff = Some(Rc::new(diff));
            }
            let (stays, moves): (Vec<String>, Vec<String>) = watch.views.keys().cloned().partition(|v| watch.has.get(v) == Some(&digest));
            for view in &moves {
                watch.has.insert(view.clone(), digest.clone());
            }
            (stays, moves, watch.note(id))
        };
        self.tell_to(&stays, Note { content: id.into(), serial: note.serial, updating: false, diff: None });
        self.tell_to(&moves, note);
    }
}

fn work(id: String, folder: String, args: Vec<String>, inbox: Receiver<Control>, changes: Sender<Control>, events: crate::runtime::Events) {
    let mut show = HashSet::new();
    let diff = kanna_diff::load(&folder, &args, &show);
    let top = PathBuf::from(&diff.top);
    let dirs: Vec<PathBuf> = [&diff.git_dir, &diff.common_dir].into_iter().filter(|d| !d.is_empty()).map(PathBuf::from).collect();
    let _ = events.send(Event::Diff { id: id.clone(), diff: Loaded::pack(&diff) });
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        if let Some(event) = event.ok().filter(crate::fswatch::changed) {
            let _ = changes.send(Control::Changed(event.paths));
        }
    })
    .ok();
    if let Some(watcher) = watcher.as_mut() {
        let root = if diff.top.is_empty() { PathBuf::from(&folder) } else { top.clone() };
        let _ = watcher.watch(&root, RecursiveMode::Recursive);
        for dir in &dirs {
            if !dir.starts_with(&root) {
                let _ = watcher.watch(dir, RecursiveMode::Recursive);
            }
        }
    }
    loop {
        let mut changed: Vec<PathBuf> = vec![];
        let mut asked = false;
        match inbox.recv() {
            Ok(Control::Stop) | Err(_) => return,
            Ok(Control::Show(next)) => {
                show = next;
                asked = true;
            }
            Ok(Control::Changed(paths)) => changed.extend(paths),
        }
        loop {
            match inbox.recv_timeout(QUIET) {
                Ok(Control::Stop) | Err(RecvTimeoutError::Disconnected) => return,
                Ok(Control::Show(next)) => {
                    show = next;
                    asked = true;
                }
                Ok(Control::Changed(paths)) => changed.extend(paths),
                Err(RecvTimeoutError::Timeout) => break,
            }
        }
        if !asked && !matters(&changed, &top, &dirs) {
            continue;
        }
        let _ = events.send(Event::DiffUpdating { id: id.clone() });
        let diff = kanna_diff::load(&folder, &args, &show);
        let _ = events.send(Event::Diff { id: id.clone(), diff: Loaded::pack(&diff) });
    }
}

fn matters(paths: &[PathBuf], top: &Path, dirs: &[PathBuf]) -> bool {
    let mut files = vec![];
    for path in paths {
        if let Some(dir) = dirs.iter().find(|d| path.starts_with(d)) {
            let inside = path.strip_prefix(dir).unwrap_or(path);
            let first = inside.components().next().map(|c| c.as_os_str().to_string_lossy().into_owned()).unwrap_or_default();
            if !matches!(first.as_str(), "objects" | "logs" | "worktrees" | "hooks" | "lfs") && !inside.to_string_lossy().ends_with(".lock") {
                return true;
            }
            continue;
        }
        if let Ok(inside) = path.strip_prefix(top) {
            if inside.components().next().is_some_and(|c| c.as_os_str() == ".git") {
                continue;
            }
            files.push(inside.to_string_lossy().into_owned());
        }
    }
    if files.is_empty() {
        return false;
    }
    let ignored = kanna_diff::ignored(&files, &top.to_string_lossy());
    files.iter().any(|f| !ignored.contains(f))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn diffs() -> (Diffs, crate::runtime::Inbox) {
        let (events, inbox) = crate::runtime::channel();
        (Diffs::new(events), inbox)
    }

    fn folder() -> String {
        std::env::temp_dir().to_string_lossy().into_owned()
    }

    #[test]
    fn views_of_one_diff_share_its_watcher_until_the_last_leaves() {
        let (diffs, _inbox) = diffs();
        let args = json!({ "path": folder(), "args": ["--staged"] });
        let first = diffs.subscribe("app1:p5", &args).unwrap();
        let second = diffs.subscribe("app1:p6", &args).unwrap();
        assert_eq!(first["content"], second["content"]);
        assert_eq!(diffs.list().as_array().unwrap().len(), 1);
        assert_eq!(diffs.list()[0]["views"], json!(["app1:p5", "app1:p6"]));
        diffs.unsubscribe("app1:p5");
        assert_eq!(diffs.list()[0]["views"], json!(["app1:p6"]));
        diffs.unsubscribe("app1:p6");
        assert_eq!(diffs.list(), json!([]));
    }

    #[test]
    fn other_args_are_another_diff_and_a_view_moves_to_it() {
        let (diffs, _inbox) = diffs();
        let staged = diffs.subscribe("app1:p5", &json!({ "path": folder(), "args": ["--staged"] })).unwrap();
        let plain = diffs.subscribe("app1:p5", &json!({ "path": folder() })).unwrap();
        assert_ne!(staged["content"], plain["content"]);
        assert_eq!(diffs.list().as_array().unwrap().len(), 1);
        assert_eq!(diffs.list()[0]["args"], json!([]));
        assert_eq!(diff_id(&folder(), &[]), plain["content"].as_str().unwrap());
    }

    #[test]
    fn an_app_leaving_drops_only_its_views() {
        let (diffs, _inbox) = diffs();
        let args = json!({ "path": folder() });
        diffs.subscribe("app1:p5", &args).unwrap();
        diffs.subscribe("app2:p5", &args).unwrap();
        diffs.leave(|view| view.starts_with("app1:"));
        assert_eq!(diffs.list()[0]["views"], json!(["app2:p5"]));
        diffs.leave(|view| view.starts_with("app2:"));
        assert_eq!(diffs.list(), json!([]));
    }

    #[test]
    fn the_files_shown_are_every_views_together() {
        let (diffs, _inbox) = diffs();
        let args = json!({ "path": folder() });
        diffs.subscribe("app1:p5", &args).unwrap();
        diffs.subscribe("app1:p6", &args).unwrap();
        diffs.show("app1:p5", &json!(["a.rs"]));
        diffs.show("app1:p6", &json!(["b.rs"]));
        let shown = |diffs: &Diffs| diffs.watches.borrow().values().next().unwrap().show.clone();
        assert_eq!(shown(&diffs), HashSet::from(["a.rs".to_string(), "b.rs".to_string()]));
        diffs.unsubscribe("app1:p6");
        assert_eq!(shown(&diffs), HashSet::from(["a.rs".to_string()]));
    }

    fn git(dir: &Path, args: &[&str]) {
        let ok = std::process::Command::new("git").arg("-C").arg(dir).args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"]).args(args).output().unwrap().status.success();
        assert!(ok, "git {args:?}");
    }

    fn reloads(inbox: &mut crate::runtime::Inbox, wait: Duration) -> usize {
        let until = std::time::Instant::now() + wait;
        let mut count = 0;
        while std::time::Instant::now() < until {
            match inbox.try_recv() {
                Ok(Event::DiffUpdating { .. }) => count += 1,
                Ok(_) => {}
                Err(_) => std::thread::sleep(Duration::from_millis(20)),
            }
        }
        count
    }

    fn reloaded(inbox: &mut crate::runtime::Inbox) -> bool {
        let until = std::time::Instant::now() + Duration::from_secs(60);
        let mut started = false;
        while std::time::Instant::now() < until {
            match inbox.try_recv() {
                Ok(Event::DiffUpdating { .. }) => started = true,
                Ok(Event::Diff { .. }) if started => return true,
                Ok(_) => {}
                Err(_) => std::thread::sleep(Duration::from_millis(20)),
            }
        }
        false
    }

    #[test]
    fn the_watch_reloads_on_a_write_and_not_on_a_read_or_its_own_load() {
        let dir = std::env::temp_dir().join(format!("kanna-diff-watch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir = std::fs::canonicalize(&dir).unwrap();
        git(&dir, &["init", "-q"]);
        std::fs::write(dir.join("a.txt"), "one\n").unwrap();
        std::fs::write(dir.join("b.txt"), "one\n").unwrap();
        git(&dir, &["add", "."]);
        git(&dir, &["commit", "-qm", "first"]);
        std::fs::write(dir.join("a.txt"), "two\n").unwrap();
        let (events, mut inbox) = crate::runtime::channel();
        let (to, from) = mpsc::channel();
        let changes = to.clone();
        let folder = dir.to_string_lossy().into_owned();
        let worker = std::thread::spawn(move || work("d".into(), folder, vec![], from, changes, events));
        let _ = to.send(Control::Show(HashSet::from(["a.txt".to_string(), "b.txt".to_string()])));
        assert!(reloaded(&mut inbox), "a view's files didn't load the diff");
        assert_eq!(reloads(&mut inbox, Duration::from_secs(2)), 0, "the diff's first loads reloaded it");
        for _ in 0..5 {
            std::fs::read_to_string(dir.join("a.txt")).unwrap();
            std::fs::read_to_string(dir.join("b.txt")).unwrap();
            std::thread::sleep(Duration::from_millis(100));
        }
        assert_eq!(reloads(&mut inbox, Duration::from_secs(2)), 0, "reading files reloaded the diff");
        std::fs::write(dir.join("b.txt"), "two\n").unwrap();
        assert!(reloaded(&mut inbox), "a write didn't reload the diff");
        reloads(&mut inbox, Duration::from_secs(2));
        assert_eq!(reloads(&mut inbox, Duration::from_secs(2)), 0, "the diff's own load reloaded it");
        let _ = to.send(Control::Stop);
        worker.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_diff_goes_in_pieces_that_put_back_together_are_the_whole_diff() {
        let mut diff = kanna_diff::Diff { folder: "/r".into(), ..Default::default() };
        for i in 0..400 {
            let mut file = kanna_diff::patch::untracked(&format!("f{i}.txt"), "x".repeat(2000).as_bytes());
            file.size = Some(2000);
            diff.files.push(file);
        }
        let loaded = Loaded::pack(&diff);
        assert!(loaded.pieces.len() > 1);
        let lines = loaded.lines("diff-1", 7);
        assert!(lines.iter().all(|l| l.len() <= PIECE_BYTES + 200 && l.ends_with(b"\n")));
        let messages: Vec<Value> = lines.iter().map(|l| serde_json::from_slice(l).unwrap()).collect();
        assert_eq!(messages[0]["args"]["pieces"], json!(loaded.pieces.len()));
        assert_eq!(messages[0]["args"]["diff"]["added"], json!(400));
        let files: Vec<Value> = messages[1..].iter().flat_map(|m| m["args"]["files"].as_array().unwrap().clone()).collect();
        assert_eq!(Value::Array(files), diff.to_json()["files"]);
        assert_eq!(Loaded::pack(&diff).digest, loaded.digest);
        diff.files[3].added += 1;
        assert_ne!(Loaded::pack(&diff).digest, loaded.digest);
    }

    #[test]
    fn a_view_that_has_the_latest_diff_isnt_sent_it_again() {
        let (diffs, _inbox) = diffs();
        let args = json!({ "path": folder() });
        diffs.subscribe("app1:p5", &args).unwrap();
        let id = diff_id(&folder(), &[]);
        diffs.loaded(&id, Loaded::pack(&kanna_diff::Diff::default()));
        let digest = diffs.watches.borrow()[&id].diff.as_ref().unwrap().digest.clone();
        assert!(diffs.resend("app1:p5").is_none());
        diffs.subscribe("app1:p6", &json!({ "path": folder(), "have": "other" })).unwrap();
        assert!(diffs.resend("app1:p6").is_some());
        assert!(diffs.resend("app1:p6").is_none());
        diffs.subscribe("app2:p5", &json!({ "path": folder(), "have": digest })).unwrap();
        assert!(diffs.resend("app2:p5").is_none());
        let told = Rc::new(RefCell::new(vec![]));
        let seen = told.clone();
        *diffs.on_diff.borrow_mut() = Some(Box::new(move |views, note| seen.borrow_mut().push((views.to_vec(), note.diff.is_some()))));
        diffs.subscribe("app3:p5", &json!({ "path": folder(), "have": "old" })).unwrap();
        diffs.loaded(&id, Loaded::pack(&kanna_diff::Diff::default()));
        let mut told = told.borrow().clone();
        told.iter_mut().for_each(|(views, _)| views.sort());
        assert_eq!(told, vec![(vec!["app1:p5".to_string(), "app1:p6".to_string(), "app2:p5".to_string()], false), (vec!["app3:p5".to_string()], true)]);
    }

    #[test]
    fn a_diff_without_a_folder_is_refused() {
        let (diffs, _inbox) = diffs();
        let error = diffs.subscribe("app1:p5", &json!({ "args": [] })).unwrap_err();
        assert_eq!(error.code, "bad_request");
        assert_eq!(diffs.list(), json!([]));
    }
}
