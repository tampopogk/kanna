use crate::origin;
use crate::task_scripts;
use crate::tasks::{git, make_worktree};
use crate::Event;
use kanna_mux::json::{json, num, string, Value};
use notify::{RecursiveMode, Watcher};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

const QUIET: Duration = Duration::from_millis(200);

pub const KANNA: &str = "kanna";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mark {
    pub head: String,
    pub branch: String,
    pub at: f64,
    pub queue: Option<String>,
}

impl Mark {
    pub fn to_value(&self) -> Value {
        let mut value = json!({ "head": self.head, "branch": self.branch, "at": num(self.at) });
        if let Some(queue) = &self.queue {
            value["queue"] = json!(queue);
        }
        value
    }

    pub fn from_value(value: Option<&Value>) -> Option<Mark> {
        let value = value?;
        Some(Mark { head: string(value, "head")?.to_string(), branch: string(value, "branch").unwrap_or_default().to_string(), at: value.get("at").and_then(Value::as_f64).unwrap_or(0.0), queue: string(value, "queue").map(String::from) })
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Base {
    pub id: String,
    pub branch: String,
    pub head: String,
}

impl Base {
    pub fn to_value(&self) -> Value {
        json!({ "id": self.id, "branch": self.branch, "head": self.head })
    }

    pub fn list(value: Option<&Value>) -> Vec<Base> {
        value.and_then(Value::as_array).into_iter().flatten().filter_map(|b| Some(Base { id: string(b, "id")?.to_string(), branch: string(b, "branch").unwrap_or_default().to_string(), head: string(b, "head")?.to_string() })).collect()
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Conflict {
    pub heads: Vec<String>,
    pub why: String,
}

impl Conflict {
    pub fn to_value(&self) -> Value {
        json!({ "heads": self.heads, "why": self.why })
    }

    pub fn from_value(value: Option<&Value>) -> Option<Conflict> {
        let value = value?;
        Some(Conflict { heads: value.get("heads")?.as_array()?.iter().filter_map(Value::as_str).map(String::from).collect(), why: string(value, "why").unwrap_or_default().to_string() })
    }
}

pub fn ids(list: Option<&Value>) -> Vec<String> {
    list.and_then(Value::as_array).map_or(vec![], |ids| ids.iter().filter_map(Value::as_str).map(String::from).collect())
}

#[derive(Debug)]
pub enum Made {
    Worktree { folder: String, branch: String, bases: Vec<Base>, on_main: bool },
    Conflict(String),
}

pub fn in_main(repo: &Path, head: &str) -> bool {
    contains(repo, head, &origin::head_of(repo))
}

pub fn contains(repo: &Path, ancestor: &str, of: &str) -> bool {
    origin::contains(repo, ancestor, of)
}

#[cfg(test)]
pub fn make(repo: &Path, name: &str, bases: Vec<Base>) -> Result<Made, String> {
    make_saying(repo, name, bases, |_| {})
}

pub fn make_saying(repo: &Path, name: &str, bases: Vec<Base>, decided: impl FnOnce(bool)) -> Result<Made, String> {
    let born = git(repo, &["rev-parse", "--verify", "--quiet", "HEAD"]).is_ok();
    let bases: Vec<Base> = bases.into_iter().filter(|b| !(born && in_main(repo, &b.head))).collect();
    let main = origin::main_of(repo).filter(origin::Main::from_origin).map(|main| main.head);
    let on_main = bases.is_empty() && (main.is_some() || origin::has_origin(repo));
    decided(on_main);
    let (folder, branch) = make_worktree(repo, name, match bases.as_slice() {
        [one] => Some(one.head.as_str()),
        _ => main.as_deref(),
    })?;
    if bases.len() > 1 {
        let here = Path::new(&folder);
        for base in &bases {
            let said = format!("Merge {} ({})", if base.branch.is_empty() { &base.head } else { &base.branch }, base.id);
            if let Err(error) = git(here, &["merge", "--no-edit", "-m", &said, &base.head]) {
                let _ = git(here, &["merge", "--abort"]);
                let _ = git(repo, &["worktree", "remove", "--force", &folder]);
                let _ = git(repo, &["branch", "-D", name]);
                let error = error.lines().next().filter(|l| !l.is_empty()).map_or(String::new(), |l| format!(" ({l})"));
                return Ok(Made::Conflict(format!("merging {}'s branch {} conflicts{error}", base.id, base.branch)));
            }
        }
        task_scripts::record_base(here);
    }
    Ok(Made::Worktree { folder, branch, bases, on_main })
}

pub enum Heads {
    Repos(HashSet<PathBuf>),
    Changed(Option<Vec<PathBuf>>),
}

pub fn follow_heads(events: crate::runtime::Events) -> Sender<Heads> {
    let (to, inbox) = mpsc::channel();
    let changes = to.clone();
    std::thread::spawn(move || {
        let watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
            if event.as_ref().is_ok_and(|e| !crate::fswatch::changed(e)) {
                return;
            }
            let _ = changes.send(Heads::Changed(event.ok().filter(|e| !e.need_rescan()).map(|e| e.paths)));
        });
        match watcher {
            Ok(watcher) => heads(watcher, inbox, events),
            Err(error) => log!("kanna-daemon: can't watch ready branches' heads: {error}"),
        }
    });
    to
}

fn heads(mut watcher: impl Watcher, inbox: Receiver<Heads>, events: crate::runtime::Events) {
    let mut dirs: HashMap<PathBuf, PathBuf> = HashMap::new();
    loop {
        let Ok(first) = inbox.recv() else { return };
        let mut moved = take(first, &mut watcher, &mut dirs);
        loop {
            match inbox.recv_timeout(QUIET) {
                Ok(next) => moved |= take(next, &mut watcher, &mut dirs),
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
        if moved && events.send(Event::Heads).is_err() {
            return;
        }
    }
}

fn take(heads: Heads, watcher: &mut impl Watcher, dirs: &mut HashMap<PathBuf, PathBuf>) -> bool {
    match heads {
        Heads::Changed(None) => true,
        Heads::Changed(Some(paths)) => paths.iter().any(|path| dirs.values().any(|dir| moves_a_head(dir, path))),
        Heads::Repos(repos) => {
            for (_, dir) in dirs.extract_if(|repo, _| !repos.contains(repo)) {
                let _ = watcher.unwatch(&dir);
            }
            let mut added = false;
            for repo in repos {
                if dirs.contains_key(&repo) {
                    continue;
                }
                let Some(dir) = common_dir(&repo) else { continue };
                match watcher.watch(&dir, RecursiveMode::Recursive) {
                    Ok(()) => {
                        dirs.insert(repo, dir);
                        added = true;
                    }
                    Err(error) => log!("kanna-daemon: can't watch {}: {error}", dir.display()),
                }
            }
            added
        }
    }
}

fn common_dir(repo: &Path) -> Option<PathBuf> {
    let dir = git(repo, &["rev-parse", "--path-format=absolute", "--git-common-dir"]).ok()?;
    std::fs::canonicalize(dir).ok()
}

pub fn moves_a_head(dir: &Path, path: &Path) -> bool {
    let Ok(inside) = path.strip_prefix(dir) else { return false };
    if inside.extension().is_some_and(|e| e == "lock") {
        return false;
    }
    let parts: Vec<&str> = inside.iter().filter_map(|c| c.to_str()).collect();
    match parts.as_slice() {
        ["HEAD"] | ["packed-refs"] => true,
        ["refs", "heads" | "remotes" | "kanna", ..] => true,
        ["worktrees", _, "HEAD"] => true,
        _ => false,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Where {
    Folder(PathBuf),
    Branch(String),
}

pub fn head(repo: &Path, at: &Where) -> Option<String> {
    match at {
        Where::Folder(folder) if folder.is_dir() => git(folder, &["rev-parse", "--verify", "--quiet", "HEAD"]).ok(),
        Where::Folder(_) => None,
        Where::Branch(branch) if !branch.is_empty() => git(repo, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{branch}")]).ok(),
        Where::Branch(_) => None,
    }
}

pub fn dirty(folder: &Path) -> Result<bool, String> {
    git(folder, &["status", "--porcelain", "--untracked-files=no"]).map(|out| !out.is_empty())
}

#[derive(Clone, Debug)]
pub struct Probe {
    pub id: String,
    pub repo: PathBuf,
    pub at: Where,
    pub bases: Vec<(Base, Where)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Seen {
    pub id: String,
    pub head: Option<String>,
    pub main: Option<String>,
    pub bases: Vec<SeenBase>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SeenBase {
    pub id: String,
    pub head: String,
    pub merged: bool,
    pub contained: bool,
}

pub fn look(probes: Vec<Probe>) -> Vec<Seen> {
    let mut heads: HashMap<String, Option<String>> = probes.iter().map(|p| (p.id.clone(), head(&p.repo, &p.at))).collect();
    probes
        .into_iter()
        .map(|probe| {
            let head = heads[&probe.id].clone();
            let main = origin::main_of(&probe.repo).map(|main| main.merge_name());
            let bases = match &head {
                None => vec![],
                Some(tip) => probe
                    .bases
                    .iter()
                    .map(|(base, at)| {
                        let now = heads.entry(base.id.clone()).or_insert_with(|| self::head(&probe.repo, at)).clone().unwrap_or_else(|| base.head.clone());
                        let merged = in_main(&probe.repo, &now);
                        SeenBase { id: base.id.clone(), contained: merged || contains(&probe.repo, &now, tip), merged, head: now }
                    })
                    .collect(),
            };
            Seen { id: probe.id, head, main, bases }
        })
        .collect()
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Task {
    pub id: String,
    pub claimed: Option<Mark>,
    pub bases: Vec<Base>,
    pub stale: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Unready { id: String },
    Merged { id: String, base: String, main: Option<String> },
    Stale { id: String, behind: Vec<String>, new: Vec<String> },
    Fresh { id: String },
}

pub fn settle(tasks: &[Task], seen: &[Seen]) -> Vec<Step> {
    let seen_of = |id: &str| seen.iter().find(|s| s.id == id && s.head.is_some());
    let mut steps = vec![];
    for task in tasks {
        let Some(seen) = seen_of(&task.id) else { continue };
        if task.claimed.as_ref().is_some_and(|mark| seen.head.as_ref() != Some(&mark.head)) {
            steps.push(Step::Unready { id: task.id.clone() });
        }
    }
    for task in tasks {
        let Some(seen) = seen_of(&task.id) else { continue };
        let mut behind = vec![];
        for base in &task.bases {
            match seen.bases.iter().find(|b| b.id == base.id) {
                Some(b) if b.merged => steps.push(Step::Merged { id: task.id.clone(), base: b.id.clone(), main: seen.main.clone() }),
                Some(b) if !b.contained => behind.push(b.id.clone()),
                _ => {}
            }
        }
        if behind == task.stale {
            continue;
        }
        steps.push(match behind.is_empty() {
            true => Step::Fresh { id: task.id.clone() },
            false => Step::Stale { id: task.id.clone(), new: behind.iter().filter(|b| !task.stale.contains(b)).cloned().collect(), behind },
        });
    }
    steps
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn task(id: &str, ready: Option<&str>, bases: &[&str]) -> Task {
        Task { id: id.into(), claimed: ready.map(|head| Mark { head: head.into(), ..Default::default() }), bases: bases.iter().map(|b| Base { id: (*b).into(), ..Default::default() }).collect(), stale: vec![] }
    }

    fn seen(id: &str, head: &str, bases: &[(&str, bool, bool)]) -> Seen {
        Seen { id: id.into(), head: Some(head.into()), main: Some("main".into()), bases: bases.iter().map(|(b, merged, contained)| SeenBase { id: (*b).into(), head: String::new(), merged: *merged, contained: *contained }).collect() }
    }

    #[test]
    fn a_claimed_task_whose_head_moves_loses_its_claim_and_only_the_tasks_built_right_on_it_go_stale() {
        let tasks = [task("a", Some("a1"), &[]), task("b", Some("b1"), &["a"]), task("c", None, &["b"])];
        let still = [seen("a", "a1", &[]), seen("b", "b1", &[("a", false, true)]), seen("c", "c1", &[("b", false, true)])];
        assert!(settle(&tasks, &still).is_empty(), "nothing moved");
        let moved = [seen("a", "a2", &[]), seen("b", "b1", &[("a", false, false)]), seen("c", "c1", &[("b", false, true)])];
        assert_eq!(settle(&tasks, &moved), vec![Step::Unready { id: "a".into() }, Step::Stale { id: "b".into(), behind: vec!["a".into()], new: vec!["a".into()] }], "b keeps its claim, and c still has b's head");
    }

    #[test]
    fn stale_is_what_git_says_so_merging_the_base_clears_it_at_once() {
        let mut tasks = [task("a", None, &[]), task("b", None, &["a", "x"])];
        tasks[1].stale = vec!["a".into()];
        let still = [seen("b", "b1", &[("a", false, false), ("x", false, true)])];
        assert!(settle(&tasks, &still).is_empty(), "still behind a, told once already");
        let more = [seen("b", "b1", &[("a", false, false), ("x", false, false)])];
        assert_eq!(settle(&tasks, &more), vec![Step::Stale { id: "b".into(), behind: vec!["a".into(), "x".into()], new: vec!["x".into()] }]);
        let caught_up = [seen("b", "b2", &[("a", false, true), ("x", false, true)])];
        assert_eq!(settle(&tasks, &caught_up), vec![Step::Fresh { id: "b".into() }], "no command clears it");
    }

    #[test]
    fn a_base_in_main_is_dropped_and_leaves_nothing_stale() {
        let mut tasks = [task("a", None, &[]), task("b", None, &["a"]), task("c", None, &[])];
        tasks[1].stale = vec!["a".into()];
        tasks[2].stale = vec!["gone".into()];
        let merged = [seen("b", "b1", &[("a", true, true)]), seen("c", "c1", &[])];
        assert_eq!(settle(&tasks, &merged), vec![Step::Merged { id: "b".into(), base: "a".into(), main: Some("main".into()) }, Step::Fresh { id: "b".into() }, Step::Fresh { id: "c".into() }], "a task stale on a base it no longer has is fresh");
    }

    fn sh(dir: &Path, script: &str) {
        let out = Command::new("/bin/sh").arg("-c").arg(script).current_dir(dir).env("GIT_AUTHOR_NAME", "e").env("GIT_AUTHOR_EMAIL", "e@e").env("GIT_COMMITTER_NAME", "e").env("GIT_COMMITTER_EMAIL", "e@e").output().unwrap();
        assert!(out.status.success(), "{script}: {}", String::from_utf8_lossy(&out.stderr));
    }

    fn rev(dir: &Path, what: &str) -> String {
        git(dir, &["rev-parse", what]).unwrap()
    }

    #[test]
    fn a_stacked_worktree_starts_from_its_one_base_or_from_main_with_several_merged_in_and_a_conflict_leaves_nothing() {
        let dir = std::env::temp_dir().join(format!("kanna-stacks-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir = std::fs::canonicalize(&dir).unwrap();
        sh(&dir, "git init -q -b main && git commit -q --allow-empty -m first && git config user.name e && git config user.email e@e");
        sh(&dir, "git checkout -q -b a && echo a >a && git add a && git commit -q -m a && git checkout -q -b b main && echo b >b && git add b && git commit -q -m b && git checkout -q -b x main && echo x >a && git add a && git commit -q -m x && git checkout -q main");
        let base = |id: &str| Base { id: format!("task-{id}"), branch: id.into(), head: rev(&dir, id) };
        let Made::Worktree { folder, bases, .. } = make(&dir, "task-00000001", vec![base("a")]).unwrap() else { panic!("one base") };
        assert_eq!(rev(Path::new(&folder), "HEAD"), rev(&dir, "a"));
        assert_eq!(bases, vec![base("a")]);
        let Made::Worktree { folder, bases, .. } = make(&dir, "task-00000002", vec![base("a"), base("b")]).unwrap() else { panic!("two bases") };
        assert!(contains(&dir, &rev(&dir, "a"), &rev(Path::new(&folder), "HEAD")) && contains(&dir, &rev(&dir, "b"), &rev(Path::new(&folder), "HEAD")));
        assert_eq!(bases.len(), 2);
        let Made::Conflict(why) = make(&dir, "task-00000003", vec![base("a"), base("x")]).unwrap() else { panic!("a conflict") };
        assert!(why.contains("task-x's branch x conflicts"), "{why}");
        assert!(!dir.join(".kanna-worktrees/task-00000003").exists() && git(&dir, &["rev-parse", "--verify", "--quiet", "refs/heads/task-00000003"]).is_err(), "a conflict leaves no worktree or branch");
        sh(&dir, "git merge -q --no-edit a");
        let Made::Worktree { bases, .. } = make(&dir, "task-00000004", vec![base("a")]).unwrap() else { panic!("in main") };
        assert!(bases.is_empty(), "a base in main is no base");
        let probe = Probe { id: "t".into(), repo: dir.clone(), at: Where::Folder(PathBuf::from(&folder)), bases: vec![(base("a"), Where::Branch("a".into())), (base("x"), Where::Branch("x".into()))] };
        let seen = look(vec![probe]);
        assert_eq!(seen[0].bases.iter().map(|b| (b.merged, b.contained)).collect::<Vec<_>>(), vec![(true, true), (false, false)]);
        assert_eq!(seen[0].main.as_deref(), Some("main"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_a_branch_or_head_moving_is_a_head_moving() {
        let dir = Path::new("/r/.git");
        for (path, moves) in [("refs/heads/task-1", true), ("refs/heads/a/b", true), ("HEAD", true), ("packed-refs", true), ("worktrees/task-1/HEAD", true), ("refs/heads/task-1.lock", false), ("objects/ab/cd", false), ("logs/refs/heads/task-1", false), ("worktrees/task-1/index", false), ("index", false), ("refs/remotes/origin/main", true), ("refs/kanna/stand-in", true), ("refs/remotes/origin/main.lock", false)] {
            assert_eq!(moves_a_head(dir, &dir.join(path)), moves, "{path}");
        }
        assert!(!moves_a_head(dir, Path::new("/elsewhere/HEAD")));
    }

    #[test]
    fn a_commit_on_a_followed_repos_branch_says_heads_moved() {
        let dir = std::env::temp_dir().join(format!("kanna-heads-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir = std::fs::canonicalize(&dir).unwrap();
        sh(&dir, "git init -q -b main && git config user.name e && git config user.email e@e && git commit -q --allow-empty -m first && git worktree add -q -b t wt");
        let (events, mut inbox) = crate::runtime::channel();
        let heads = follow_heads(events);
        heads.send(Heads::Repos(HashSet::from([dir.clone()]))).unwrap();
        assert!(matches!(crate::runtime::next(&mut inbox, Duration::from_secs(5)), Ok(Event::Heads)), "following a repo looks at it once");
        assert!(crate::runtime::next(&mut inbox, Duration::from_millis(800)).is_err(), "nothing moved");
        sh(&dir.join("wt"), "echo x >x");
        assert!(crate::runtime::next(&mut inbox, Duration::from_millis(800)).is_err(), "a file in a worktree isn't a head");
        sh(&dir.join("wt"), "git add x && git commit -q -m x");
        assert!(matches!(crate::runtime::next(&mut inbox, Duration::from_secs(5)), Ok(Event::Heads)), "a commit moves its branch");
        heads.send(Heads::Repos(HashSet::new())).unwrap();
        std::thread::sleep(QUIET * 2);
        while inbox.try_recv().is_ok() {}
        sh(&dir.join("wt"), "git commit -q --allow-empty -m y");
        assert!(crate::runtime::next(&mut inbox, Duration::from_millis(800)).is_err(), "an unfollowed repo is left alone");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
