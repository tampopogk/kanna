use crate::files::{absolute, Place, GATHER, QUIET};
use crate::reads;
use crate::Event;
use kanna_mux::json::{Map, Value};
use kanna_mux::KmuxError;
use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use serde_json::json;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::Instant;

pub type Stamps = BTreeMap<String, Option<String>>;

type OnImages = Box<dyn Fn(&[String], &Value)>;

enum Control {
    Changed(Vec<PathBuf>),
    Watch(BTreeSet<String>),
    Stop,
}

pub struct Images {
    events: crate::runtime::Events,
    control: RefCell<Option<Sender<Control>>>,
    views: RefCell<HashMap<String, BTreeSet<String>>>,
    stamps: RefCell<Stamps>,
    pub on_images: RefCell<Option<OnImages>>,
}

impl Images {
    pub fn new(events: crate::runtime::Events) -> Images {
        Images { events, control: RefCell::new(None), views: RefCell::default(), stamps: RefCell::default(), on_images: RefCell::new(None) }
    }

    pub fn subscribe(&self, view: &str, args: &Value) -> Result<Map, KmuxError> {
        let bad = || KmuxError::new("bad_request", "file.images needs the paths of the images a doc shows");
        let paths: BTreeSet<String> = args["paths"].as_array().ok_or_else(bad)?.iter().map(|p| p.as_str().filter(|p| !p.is_empty()).map(absolute).ok_or_else(bad)).collect::<Result<_, _>>()?;
        let known: Map = self.stamps.borrow().iter().filter(|(path, _)| paths.contains(*path)).map(|(path, stamp)| (path.clone(), json!(stamp))).collect();
        if paths.is_empty() {
            self.views.borrow_mut().remove(view);
        } else {
            self.views.borrow_mut().insert(view.to_string(), paths);
        }
        self.watch();
        Ok(Map::from_iter([("stamps".to_string(), Value::Object(known))]))
    }

    pub fn leave(&self, gone: impl Fn(&str) -> bool) {
        let before = self.views.borrow().len();
        self.views.borrow_mut().retain(|view, _| !gone(view));
        if self.views.borrow().len() != before {
            self.watch();
        }
    }

    fn watch(&self) {
        let shown: BTreeSet<String> = self.views.borrow().values().flatten().cloned().collect();
        self.stamps.borrow_mut().retain(|path, _| shown.contains(path));
        let mut control = self.control.borrow_mut();
        if control.is_none() && !shown.is_empty() {
            let (sender, inbox) = mpsc::channel();
            let (changes, events) = (sender.clone(), self.events.clone());
            let _ = std::thread::Builder::new().name("kanna.images".into()).spawn(move || Work::new(changes, events).run(&inbox));
            *control = Some(sender);
        }
        if let Some(control) = control.as_ref() {
            let _ = control.send(Control::Watch(shown));
        }
    }

    pub fn loaded(&self, read: Stamps) {
        let views = self.views.borrow();
        let mut changed = Map::new();
        for (path, stamp) in read {
            if views.values().any(|paths| paths.contains(&path)) && self.stamps.borrow().get(&path) != Some(&stamp) {
                changed.insert(path.clone(), json!(stamp));
                self.stamps.borrow_mut().insert(path, stamp);
            }
        }
        let viewers: Vec<String> = views.iter().filter(|(_, paths)| paths.iter().any(|path| changed.contains_key(path))).map(|(view, _)| view.clone()).collect();
        drop(views);
        if let Some(on_images) = self.on_images.borrow().as_ref().filter(|_| !viewers.is_empty()) {
            on_images(&viewers, &json!({ "stamps": changed }));
        }
    }
}

impl Drop for Images {
    fn drop(&mut self) {
        if let Some(control) = self.control.borrow().as_ref() {
            let _ = control.send(Control::Stop);
        }
    }
}

struct Image {
    place: Place,
    stamp: Option<String>,
}

fn look(path: &str) -> Image {
    let real = reads::resolve(path);
    let place = match &real {
        Err(error) if error.code == "not_local" => Place::nowhere(),
        _ => Place::of(Path::new(path)),
    };
    Image { place, stamp: real.ok().and_then(|real| std::fs::metadata(real).ok()).map(|meta| reads::stamp(&meta)) }
}

struct Work {
    watcher: Option<RecommendedWatcher>,
    events: crate::runtime::Events,
    images: BTreeMap<String, Image>,
    dirs: BTreeSet<PathBuf>,
}

impl Work {
    fn new(changes: Sender<Control>, events: crate::runtime::Events) -> Work {
        let watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
            if let Ok(event) = event {
                let _ = changes.send(Control::Changed(event.paths));
            }
        })
        .ok();
        Work { watcher, events, images: BTreeMap::new(), dirs: BTreeSet::new() }
    }

    fn run(mut self, inbox: &Receiver<Control>) {
        while let Ok(control) = inbox.recv() {
            let mut changed = match control {
                Control::Stop => return,
                Control::Watch(paths) => {
                    self.show(paths);
                    continue;
                }
                Control::Changed(paths) => paths,
            };
            let gathered = Instant::now() + GATHER;
            while Instant::now() < gathered {
                match inbox.recv_timeout(QUIET) {
                    Ok(Control::Stop) | Err(RecvTimeoutError::Disconnected) => return,
                    Ok(Control::Watch(paths)) => self.show(paths),
                    Ok(Control::Changed(paths)) => changed.extend(paths),
                    Err(RecvTimeoutError::Timeout) => break,
                }
            }
            let touched: Vec<String> = self.images.iter().filter(|(_, image)| image.place.touched(&changed)).map(|(path, _)| path.clone()).collect();
            self.look_again(touched);
        }
    }

    fn show(&mut self, paths: BTreeSet<String>) {
        self.images.retain(|path, _| paths.contains(path));
        let added: Vec<String> = paths.into_iter().filter(|path| !self.images.contains_key(path)).collect();
        let mut read = Stamps::new();
        for path in added {
            let image = look(&path);
            read.insert(path.clone(), image.stamp.clone());
            self.images.insert(path, image);
        }
        self.send(read);
        if self.follow() {
            self.look_again(self.images.keys().cloned().collect());
        }
    }

    fn look_again(&mut self, mut paths: Vec<String>) {
        while !paths.is_empty() {
            let mut read = Stamps::new();
            for path in paths {
                let image = look(&path);
                if self.images.get(&path).is_some_and(|before| before.stamp != image.stamp) {
                    read.insert(path.clone(), image.stamp.clone());
                }
                self.images.insert(path, image);
            }
            self.send(read);
            paths = if self.follow() { self.images.keys().cloned().collect() } else { vec![] };
        }
    }

    fn follow(&mut self) -> bool {
        let dirs: BTreeSet<PathBuf> = self.images.values().flat_map(|image| image.place.dirs.iter().cloned()).collect();
        let Some(watcher) = self.watcher.as_mut() else { return false };
        for gone in self.dirs.difference(&dirs) {
            let _ = watcher.unwatch(gone);
        }
        let mut added = false;
        for new in dirs.difference(&self.dirs) {
            added = true;
            let _ = watcher.watch(new, RecursiveMode::NonRecursive);
        }
        self.dirs = dirs;
        added
    }

    fn send(&self, read: Stamps) {
        if !read.is_empty() {
            let _ = self.events.send(Event::Images(read));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;
    use std::time::Duration;

    struct Shown {
        images: Images,
        inbox: crate::runtime::Inbox,
        sent: Rc<RefCell<Vec<(Vec<String>, Value)>>>,
    }

    impl Shown {
        fn new() -> Shown {
            let (events, inbox) = crate::runtime::channel();
            let images = Images::new(events);
            let sent = Rc::new(RefCell::new(vec![]));
            let heard = sent.clone();
            *images.on_images.borrow_mut() = Some(Box::new(move |views, payload| {
                let mut views = views.to_vec();
                views.sort();
                heard.borrow_mut().push((views, payload["stamps"].clone()));
            }));
            Shown { images, inbox, sent }
        }

        fn events(&mut self, wait: Duration) -> usize {
            let mut heard = 0;
            let until = Instant::now() + wait;
            while let Ok(event) = crate::runtime::next(&mut self.inbox, until.saturating_duration_since(Instant::now())) {
                if let Event::Images(read) = event {
                    heard += 1;
                    self.images.loaded(read);
                }
            }
            heard
        }

        fn stamp(&mut self, path: &str, want: impl Fn(&Value) -> bool) -> Value {
            let until = Instant::now() + Duration::from_secs(8);
            while Instant::now() < until {
                self.events(Duration::from_millis(100));
                let last = self.sent.borrow().iter().rev().find_map(|(_, stamps)| stamps.get(path).cloned());
                if let Some(stamp) = last.filter(&want) {
                    return stamp;
                }
            }
            panic!("no such stamp of {path}: {:?}", self.sent.borrow());
        }
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("kanna-images-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_change_is_sent_once_and_an_idle_image_sends_nothing() {
        let mut shown = Shown::new();
        let dir = scratch("change");
        let path = dir.join("a.png").to_string_lossy().to_string();
        std::fs::write(&path, "one").unwrap();
        let reply = shown.images.subscribe("app1:v1", &json!({ "paths": [path] })).unwrap();
        assert_eq!(reply["stamps"], json!({}));
        let first = shown.stamp(&path, Value::is_string);
        shown.events(Duration::from_millis(1500));
        assert_eq!(shown.events(Duration::from_secs(2)), 0);
        std::fs::write(dir.join("other.png"), "x").unwrap();
        assert_eq!(shown.events(Duration::from_secs(2)), 0);
        std::fs::write(&path, "two, longer").unwrap();
        let second = shown.stamp(&path, |stamp| *stamp != first);
        assert!(second.is_string());
        std::fs::remove_file(&path).unwrap();
        shown.stamp(&path, Value::is_null);
        std::fs::write(&path, "three").unwrap();
        shown.stamp(&path, Value::is_string);
    }

    #[test]
    fn an_image_in_a_folder_made_later_is_seen() {
        let mut shown = Shown::new();
        let dir = scratch("later");
        let path = dir.join("shots/deep/a.png").to_string_lossy().to_string();
        shown.images.subscribe("app1:v1", &json!({ "paths": [path] })).unwrap();
        shown.stamp(&path, Value::is_null);
        std::fs::create_dir_all(dir.join("shots/deep")).unwrap();
        std::fs::write(&path, "one").unwrap();
        shown.stamp(&path, Value::is_string);
    }

    #[test]
    fn a_second_view_gets_the_known_stamp_and_a_view_that_left_gets_nothing() {
        let mut shown = Shown::new();
        let dir = scratch("views");
        let path = dir.join("a.png").to_string_lossy().to_string();
        std::fs::write(&path, "one").unwrap();
        let args = json!({ "paths": [path] });
        shown.images.subscribe("app1:v1", &args).unwrap();
        let stamp = shown.stamp(&path, Value::is_string);
        assert_eq!(shown.images.subscribe("app2:v1", &args).unwrap()["stamps"][&path], stamp);
        shown.images.leave(|view| view.starts_with("app1:"));
        std::fs::write(&path, "two, longer").unwrap();
        shown.stamp(&path, |now| *now != stamp);
        assert_eq!(shown.sent.borrow().last().unwrap().0, ["app2:v1"]);
        shown.images.subscribe("app2:v1", &json!({ "paths": [] })).unwrap();
        assert!(shown.images.views.borrow().is_empty() && shown.images.stamps.borrow().is_empty());
        shown.images.subscribe("app2:v1", &args).unwrap();
        let before = shown.sent.borrow().len();
        shown.events(Duration::from_secs(1));
        assert!(shown.sent.borrow().len() > before, "an image shown again gets its stamp again");
    }

    #[test]
    fn paths_that_arent_a_list_of_paths_are_refused() {
        let shown = Shown::new();
        for args in [json!({}), json!({ "paths": "a.png" }), json!({ "paths": [1] }), json!({ "paths": [""] })] {
            assert_eq!(shown.images.subscribe("app1:v1", &args).unwrap_err().code, "bad_request");
        }
    }
}
