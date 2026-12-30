use crate::origin;
use crate::stacks::{self, Where};
use crate::task_scripts;
use crate::stacks::KANNA;
use crate::tasks::git;
use kanna_mux::json::{json, num, string, Value};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

const COMMITS_SHOWN: usize = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskEvent {
    MainConflicts,
    MainMoved,
    BaseMerged,
    BaseMoved,
}

impl TaskEvent {
    pub const ALL: [TaskEvent; 4] = [TaskEvent::MainConflicts, TaskEvent::MainMoved, TaskEvent::BaseMerged, TaskEvent::BaseMoved];

    pub fn name(self) -> &'static str {
        match self {
            TaskEvent::MainConflicts => "main-conflicts",
            TaskEvent::MainMoved => "main-moved",
            TaskEvent::BaseMerged => "base-merged",
            TaskEvent::BaseMoved => "base-moved",
        }
    }

    pub fn parse(name: &str) -> Option<TaskEvent> {
        TaskEvent::ALL.into_iter().find(|event| event.name() == name)
    }

    pub fn names() -> String {
        TaskEvent::ALL.map(TaskEvent::name).join(", ")
    }

    fn heard_by_default(self) -> bool {
        self != TaskEvent::MainMoved
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hears {
    added: Vec<String>,
    dropped: Vec<String>,
}

impl Hears {
    pub fn hears(&self, event: TaskEvent) -> bool {
        match event.heard_by_default() {
            true => !self.dropped.iter().any(|name| name == event.name()),
            false => self.added.iter().any(|name| name == event.name()),
        }
    }

    pub fn set(&mut self, event: TaskEvent, on: bool) {
        let name = event.name().to_string();
        self.added.retain(|n| *n != name);
        self.dropped.retain(|n| *n != name);
        if on != event.heard_by_default() {
            (if on { &mut self.added } else { &mut self.dropped }).push(name);
        }
    }

    pub fn names(&self) -> Vec<&'static str> {
        TaskEvent::ALL.into_iter().filter(|event| self.hears(*event)).map(TaskEvent::name).collect()
    }

    pub fn to_value(&self) -> Value {
        json!({ "added": self.added, "dropped": self.dropped })
    }

    pub fn from_value(value: Option<&Value>) -> Hears {
        Hears { added: stacks::ids(value.and_then(|v| v.get("added"))), dropped: stacks::ids(value.and_then(|v| v.get("dropped"))) }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sent {
    pub event: String,
    pub message: i64,
    pub about: Option<String>,
    pub at: f64,
}

impl Sent {
    pub fn to_value(&self) -> Value {
        json!({ "event": self.event, "message": self.message, "about": self.about, "at": num(self.at) })
    }

    pub fn list(value: Option<&Value>) -> Vec<Sent> {
        value
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|sent| {
                Some(Sent { event: string(sent, "event")?.to_string(), message: sent.get("message")?.as_i64()?, about: string(sent, "about").map(String::from), at: sent.get("at").and_then(Value::as_f64).unwrap_or(0.0) })
            })
            .collect()
    }

    pub fn of(sent: &[Sent], event: TaskEvent) -> Option<&Sent> {
        sent.iter().find(|s| s.event == event.name())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Main {
    pub branch: String,
    pub head: String,
}

impl Main {
    pub fn saved(text: &str) -> Option<Main> {
        let (branch, head) = text.rsplit_once(' ')?;
        Some(Main { branch: branch.to_string(), head: head.to_string() })
    }

    pub fn text(&self) -> String {
        format!("{} {}", self.branch, self.head)
    }
}

#[derive(Clone, Debug)]
pub struct Probe {
    pub repo: PathBuf,
    pub last: Option<Main>,
    pub tasks: Vec<TaskProbe>,
}

#[derive(Clone, Debug)]
pub struct TaskProbe {
    pub id: String,
    pub folder: PathBuf,
    pub conflicts: bool,
    pub commits: bool,
    pub checked: Option<Check>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Check {
    pub main: String,
    pub tip: String,
    pub conflicts: Vec<String>,
    pub tests: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Seen {
    pub repo: PathBuf,
    pub main: Main,
    pub name: String,
    pub moved: bool,
    pub tasks: Vec<SeenTask>,
    pub checks: Vec<(String, Option<Check>)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SeenTask {
    pub id: String,
    pub base: String,
    pub conflicts: Vec<String>,
    pub ahead: usize,
    pub commits: Vec<String>,
}

pub fn look(probes: Vec<Probe>) -> Vec<Seen> {
    probes
        .into_iter()
        .filter_map(|probe| {
            let found = origin::main_of(&probe.repo)?;
            let name = found.merge_name();
            let main = Main { branch: found.branch, head: found.head };
            let moved = probe.last.as_ref().is_some_and(|last| last.branch == main.branch && last.head != main.head);
            let checks = check_merges(&probe, &main);
            let tasks = match moved {
                true => probe.tasks.iter().filter_map(|task| check(&probe.repo, &main, task, checks.iter().find(|(id, _)| *id == task.id).and_then(|(_, c)| c.as_ref()))).collect(),
                false => vec![],
            };
            Some(Seen { repo: probe.repo, main, name, moved, tasks, checks })
        })
        .collect()
}

fn check_merges(probe: &Probe, main: &Main) -> Vec<(String, Option<Check>)> {
    let wanted: Vec<&TaskProbe> = probe.tasks.iter().collect();
    if wanted.is_empty() {
        return vec![];
    }
    let tips = worktree_tips(&probe.repo);
    let merged: HashSet<String> = git(&probe.repo, &["for-each-ref", &format!("--merged={}", main.head), "--format=%(objectname)", "refs/heads"]).map(|out| out.lines().map(String::from).collect()).unwrap_or_default();
    let mut checks = vec![];
    let mut due: Vec<(&TaskProbe, String)> = vec![];
    for task in wanted {
        match tips.get(&canonical(&task.folder)).cloned().flatten().filter(|tip| !merged.contains(tip)) {
            None if task.checked.is_some() => checks.push((task.id.clone(), None)),
            None => {}
            Some(tip) if task.checked.as_ref().is_some_and(|c| c.main == main.head && c.tip == tip) => {}
            Some(tip) => due.push((task, tip)),
        }
    }
    if due.is_empty() {
        return checks;
    }
    let heads: Vec<String> = due.iter().map(|(_, tip)| tip.clone()).collect();
    match conflicts_all(&probe.repo, &main.head, &heads) {
        Ok(found) => checks.extend(due.into_iter().zip(found).map(|((task, tip), merge)| (task.id.clone(), Some(Check { main: main.head.clone(), tip, conflicts: merge.conflicts, tests: merge.tests })))),
        Err(error) => log!("kanna-daemon: can't check {}'s tasks against {}: {error}", probe.repo.display(), main.branch),
    }
    checks
}

fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn worktree_tips(repo: &Path) -> HashMap<PathBuf, Option<String>> {
    let Ok(out) = git(repo, &["worktree", "list", "--porcelain"]) else { return HashMap::new() };
    let mut tips = HashMap::new();
    for block in out.split("\n\n") {
        let field = |name: &str| block.lines().find_map(|l| l.strip_prefix(name));
        let Some(path) = field("worktree ") else { continue };
        let tip = field("branch ").and(field("HEAD ")).map(String::from);
        tips.insert(canonical(Path::new(path)), tip);
    }
    tips
}

static QUARANTINES: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Merge {
    pub conflicts: Vec<String>,
    pub tests: bool,
}

pub fn conflicts_all(repo: &Path, main: &str, tips: &[String]) -> Result<Vec<Merge>, String> {
    let objects = git(repo, &["rev-parse", "--path-format=absolute", "--git-path", "objects"])?;
    let quarantine = std::env::temp_dir().join(format!("kanna-merge-tree-{}-{}", std::process::id(), QUARANTINES.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(&quarantine).map_err(|e| format!("can't make {}: {e}", quarantine.display()))?;
    let found = merges_in(repo, &quarantine, &objects, main, tips);
    let _ = std::fs::remove_dir_all(&quarantine);
    found
}

fn merges_in(repo: &Path, quarantine: &Path, objects: &str, main: &str, tips: &[String]) -> Result<Vec<Merge>, String> {
    let out = merge_trees(repo, quarantine, objects, main, tips)?;
    let mut fields = out.split(|b| *b == 0).map(|f| String::from_utf8_lossy(f).into_owned());
    let mut found = vec![];
    while found.len() < tips.len() {
        let status = fields.next().ok_or("merge-tree stopped early")?;
        let tree = fields.next().ok_or("merge-tree gave no tree")?;
        let mut files: Vec<String> = fields.by_ref().take_while(|f| !f.is_empty()).collect();
        files.sort();
        files.dedup();
        let conflicts = match status.as_str() {
            "1" => vec![],
            "0" => files,
            other => return Err(format!("merge-tree said {other:?}")),
        };
        found.push(Merged { repo: repo.to_path_buf(), tip: tips[found.len()].clone(), tree, conflicts });
    }
    let specs: Vec<String> = found.iter().flat_map(|m| crate::queue::TESTS_FILES.iter().map(|path| m.spec(path))).collect();
    let texts = blobs(repo, Some((quarantine, objects)), &specs)?;
    let mut texts = texts.into_iter();
    Ok(found
        .into_iter()
        .map(|m| {
            let (pipeline, config) = (texts.next().flatten(), texts.next().flatten());
            Merge { tests: crate::queue::has_tests(pipeline.as_deref(), config.as_deref()), conflicts: m.conflicts }
        })
        .collect())
}

#[derive(Clone, Debug)]
pub struct Merged {
    pub repo: PathBuf,
    pub tip: String,
    pub tree: String,
    pub conflicts: Vec<String>,
}

impl Merged {
    fn spec(&self, path: &str) -> String {
        let side = if self.conflicts.iter().any(|c| c == path) { &self.tip } else { &self.tree };
        format!("{side}:{path}")
    }

    pub fn files(&self, paths: &[&str]) -> Vec<Option<String>> {
        let specs: Vec<String> = paths.iter().map(|p| self.spec(p)).collect();
        blobs(&self.repo, None, &specs).unwrap_or_else(|error| {
            log!("kanna-daemon: can't read {} from the merge of {}: {error}", paths.join(", "), self.tip);
            vec![None; paths.len()]
        })
    }

    pub fn listed(&self, folder: &str) -> Vec<String> {
        let out = Command::new("git").arg("-C").arg(&self.repo).args(["ls-tree", "-z", "--name-only", &self.tree, "--", &format!("{folder}/")]).output();
        out.ok().filter(|o| o.status.success()).map(|o| o.stdout.split(|b| *b == 0).filter(|f| !f.is_empty()).map(|f| String::from_utf8_lossy(f).into_owned()).collect()).unwrap_or_default()
    }
}

pub fn blobs(repo: &Path, quarantine: Option<(&Path, &str)>, specs: &[String]) -> Result<Vec<Option<String>>, String> {
    if specs.is_empty() {
        return Ok(vec![]);
    }
    let mut command = Command::new("git");
    command.args(["-c", "core.hooksPath=/dev/null", "-c", "core.fsmonitor=false"]).arg("-C").arg(repo).args(["cat-file", "--batch"]);
    if let Some((quarantine, objects)) = quarantine {
        command.env("GIT_OBJECT_DIRECTORY", quarantine).env("GIT_ALTERNATE_OBJECT_DIRECTORIES", objects);
    }
    let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("can't run git: {e}"))?;
    let lines: String = specs.iter().map(|spec| format!("{spec}\n")).collect();
    let mut stdin = child.stdin.take().ok_or("no stdin for git")?;
    let writer = std::thread::spawn(move || stdin.write_all(lines.as_bytes()));
    let out = child.wait_with_output().map_err(|e| format!("git stopped: {e}"))?;
    let _ = writer.join();
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    let mut rest: &[u8] = &out.stdout;
    let mut found = vec![];
    for _ in specs {
        let end = rest.iter().position(|b| *b == b'\n').ok_or("cat-file stopped early")?;
        let header = String::from_utf8_lossy(&rest[..end]).into_owned();
        rest = &rest[end + 1..];
        let words: Vec<&str> = header.split(' ').collect();
        let size = match words.as_slice() {
            [_, kind, size] if *kind != "missing" && *kind != "ambiguous" => size.parse::<usize>().map_err(|_| format!("cat-file said {header:?}"))?,
            _ => {
                found.push(None);
                continue;
            }
        };
        let body = rest.get(..size).ok_or("cat-file stopped mid-object")?;
        found.push((words[1] == "blob").then(|| String::from_utf8_lossy(body).into_owned()));
        rest = rest.get(size + 1..).unwrap_or_default();
    }
    Ok(found)
}

fn merge_trees(repo: &Path, quarantine: &Path, objects: &str, main: &str, tips: &[String]) -> Result<Vec<u8>, String> {
    let mut child = Command::new("git")
        .args(["-c", "core.hooksPath=/dev/null", "-c", "core.fsmonitor=false"])
        .arg("-C")
        .arg(repo)
        .args(["merge-tree", "--stdin", "--name-only", "--no-messages", "-z"])
        .env("GIT_OBJECT_DIRECTORY", quarantine)
        .env("GIT_ALTERNATE_OBJECT_DIRECTORIES", objects)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("can't run git: {e}"))?;
    let lines: String = tips.iter().map(|tip| format!("{main} {tip}\n")).collect();
    let mut stdin = child.stdin.take().ok_or("no stdin for git")?;
    let writer = std::thread::spawn(move || stdin.write_all(lines.as_bytes()));
    let out = child.wait_with_output().map_err(|e| format!("git stopped: {e}"))?;
    let _ = writer.join();
    match out.status.success() {
        true => Ok(out.stdout),
        false => Err(String::from_utf8_lossy(&out.stderr).trim().to_string()),
    }
}


fn check(repo: &Path, main: &Main, task: &TaskProbe, checked: Option<&Check>) -> Option<SeenTask> {
    git(&task.folder, &["branch", "--show-current"]).ok().filter(|b| !b.is_empty())?;
    if task_scripts::merged(repo, &task.folder) {
        return None;
    }
    let tip = stacks::head(repo, &Where::Folder(task.folder.clone()))?;
    let base = git(repo, &["merge-base", &main.head, &tip]).ok()?;
    let conflicts = match (task.conflicts, checked.filter(|c| c.tip == tip)) {
        (true, Some(checked)) => checked.conflicts.clone(),
        (true, None) => conflicts(repo, &main.head, &tip).inspect_err(|error| log!("kanna-daemon: can't check {} against {}: {error}", task.id, main.branch)).ok()?,
        (false, _) => vec![],
    };
    let since = format!("{base}..{}", main.head);
    let (ahead, commits) = match task.commits {
        true => {
            let ahead = git(repo, &["rev-list", "--count", &since]).ok()?.parse().ok()?;
            let commits = git(repo, &["log", &format!("-{COMMITS_SHOWN}"), "--format=%h %s", &since]).ok()?;
            (ahead, commits.lines().map(String::from).collect())
        }
        false => (0, vec![]),
    };
    Some(SeenTask { id: task.id.clone(), base, conflicts, ahead, commits })
}

pub fn conflicts(repo: &Path, main: &str, tip: &str) -> Result<Vec<String>, String> {
    merged(repo, main, tip).map(|m| m.conflicts)
}

pub fn merged(repo: &Path, main: &str, tip: &str) -> Result<Merged, String> {
    let out = Command::new("git")
        .args(["-c", "core.hooksPath=/dev/null", "-c", "core.fsmonitor=false"])
        .arg("-C")
        .arg(repo)
        .args(["merge-tree", "--write-tree", "--name-only", "--no-messages", "-z", main, tip])
        .output()
        .map_err(|e| format!("can't run git: {e}"))?;
    let mut fields = out.stdout.split(|b| *b == 0).map(|f| String::from_utf8_lossy(f).into_owned());
    let tree = fields.next().filter(|t| !t.is_empty());
    let conflicts = match (out.status.code(), tree.as_ref()) {
        (Some(0), Some(_)) => vec![],
        (Some(1), Some(_)) => {
            let mut files: Vec<String> = fields.filter(|f| !f.is_empty()).collect();
            files.sort();
            files.dedup();
            files
        }
        _ => return Err(String::from_utf8_lossy(&out.stderr).trim().to_string()),
    };
    Ok(Merged { repo: repo.to_path_buf(), tip: tip.to_string(), tree: tree.unwrap_or_default(), conflicts })
}

#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Nothing,
    Tell { about: String },
    Over,
}

pub fn conflict_step(seen: &SeenTask, told: Option<&Sent>, waiting: bool) -> Step {
    let about = told.and_then(|sent| sent.about.as_deref());
    if seen.conflicts.is_empty() {
        return if about.is_some() { Step::Over } else { Step::Nothing };
    }
    let now = format!("{} {}", seen.base, seen.conflicts.join("\n"));
    if waiting || about == Some(now.as_str()) {
        return Step::Nothing;
    }
    Step::Tell { about: now }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MainHeard {
    pub text: String,
    pub head: Option<String>,
}

impl MainHeard {
    pub fn cut_short() -> MainHeard {
        MainHeard { text: "Fetching origin's main was cut short: carry on from what you have.".into(), head: None }
    }
}

pub fn fetching_text(at: &str) -> String {
    format!("Origin's main is being fetched: your worktree is at {}, main as last heard. A message from {KANNA} says when the fetch is done and how to take what came: read and plan until then, and take it before your first edit or commit. If none has come when you've nothing left to read, run `git fetch origin` and take main yourself.", short(at))
}

pub fn main_heard(repo: &Path, folder: &Path, failed: Option<&str>) -> MainHeard {
    let main = origin::main_of(repo);
    let behind = main.as_ref().and_then(|main| git(folder, &["rev-list", "--count", &format!("HEAD..{}", main.head)]).ok()?.parse::<usize>().ok()).unwrap_or(0);
    let moved = main.as_ref().filter(|_| behind > 0).map(|main| {
        let name = main.merge_name();
        format!("{name} moved to {}, {behind} commit{} your worktree doesn't have. Take them before your first edit or commit: `git merge --ff-only {name}` while your branch has no commits of its own, else `git merge {name}`.", short(&main.head), if behind == 1 { "" } else { "s" })
    });
    let text = match (failed, moved, &main) {
        (None, Some(moved), _) => format!("Origin's main is fetched: {moved}"),
        (None, None, Some(main)) => format!("Origin's main is fetched and hasn't moved: your worktree has all of it, up to {}.", short(&main.head)),
        (None, None, None) => "Origin is fetched, and has no main yet: carry on from what you have.".into(),
        (Some(why), None, _) => format!("Origin's main couldn't be fetched ({}), so it may have moved: carry on from what you have.", why.trim_end_matches('.')),
        (Some(why), Some(moved), _) => format!("Origin's main couldn't be fetched ({}), so it may have moved further. As last heard, {moved}", why.trim_end_matches('.')),
    };
    MainHeard { text, head: main.map(|main| main.head) }
}

fn short(commit: &str) -> &str {
    &commit[..commit.len().min(8)]
}

pub fn conflict_text(main: &str, files: &[String]) -> String {
    format!("{main} conflicts with your branch in {}: merge or rebase {main}, rerun your tests, then carry on with what you were doing.", files.join(", "))
}

pub fn moved_text(main: &str, seen: &SeenTask) -> String {
    let mut text = format!("{main} moved: {} commit{} your branch hasn't merged yet.", seen.ahead, if seen.ahead == 1 { "" } else { "s" });
    for commit in &seen.commits {
        text += &format!("\n{commit}");
    }
    if seen.ahead > seen.commits.len() {
        text += &format!("\nand {} older", seen.ahead - seen.commits.len());
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sh(dir: &Path, script: &str) {
        let out = Command::new("/bin/sh").arg("-c").arg(script).current_dir(dir).env("GIT_AUTHOR_NAME", "e").env("GIT_AUTHOR_EMAIL", "e@e").env("GIT_COMMITTER_NAME", "e").env("GIT_COMMITTER_EMAIL", "e@e").output().unwrap();
        assert!(out.status.success(), "{script}: {}", String::from_utf8_lossy(&out.stderr));
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("kanna-task-events-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::canonicalize(&dir).unwrap()
    }

    #[test]
    fn a_task_hears_the_defaults_and_keeps_only_what_it_changed() {
        let mut hears = Hears::default();
        assert_eq!(hears.names(), vec!["main-conflicts", "base-merged", "base-moved"]);
        hears.set(TaskEvent::MainMoved, true);
        hears.set(TaskEvent::BaseMoved, false);
        assert_eq!(hears.names(), vec!["main-conflicts", "main-moved", "base-merged"]);
        assert_eq!(hears.to_value(), json!({ "added": ["main-moved"], "dropped": ["base-moved"] }));
        assert_eq!(Hears::from_value(Some(&hears.to_value())), hears);
        hears.set(TaskEvent::MainMoved, false);
        hears.set(TaskEvent::BaseMoved, true);
        assert_eq!(hears, Hears::default(), "back at the defaults, it keeps nothing, so a new default reaches it");
        assert_eq!(Hears::from_value(None), Hears::default(), "a task from before events hears the defaults");
    }

    #[test]
    fn conflicts_name_each_file_once_and_touch_no_worktree() {
        let dir = scratch("conflicts");
        sh(&dir, "git init -q -b main && git config user.name e && git config user.email e@e && printf 'a\\n' >'a file' && printf 'b\\n' >b && printf 'c\\n' >c && git add . && git commit -q -m first && git checkout -q -b t && printf 'x\\n' >'a file' && printf 'x\\n' >b && git commit -q -am t && git checkout -q main && printf 'y\\n' >'a file' && printf 'y\\n' >b && printf 'y\\n' >c && git commit -q -am m");
        assert_eq!(conflicts(&dir, "main", "t").unwrap(), vec!["a file".to_string(), "b".to_string()]);
        assert_eq!(std::fs::read_to_string(dir.join("b")).unwrap(), "y\n");
        sh(&dir, "git checkout -q -b clean main~1 && echo z >z && git add z && git commit -q -m z && git checkout -q main");
        assert_eq!(conflicts(&dir, "main", "clean").unwrap(), Vec::<String>::new());
        let rev = |what: &str| git(&dir, &["rev-parse", what]).unwrap();
        let main = rev("main");
        assert_eq!(conflicts_all(&dir, &main, &[rev("t"), rev("clean"), rev("t")]).unwrap().into_iter().map(|m| m.conflicts).collect::<Vec<_>>(), vec![vec!["a file".to_string(), "b".to_string()], vec![], vec!["a file".to_string(), "b".to_string()]], "one git for every task");
        assert!(conflicts_all(&dir, &main, &[]).unwrap().is_empty());
        assert!(conflicts(&dir, "main", "no-such-commit").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_move_is_the_same_branch_at_a_new_commit_and_the_first_look_only_records() {
        let dir = scratch("moves");
        sh(&dir, "git init -q -b main && git config user.name e && git config user.email e@e && git commit -q --allow-empty -m first && git worktree add -q -b t wt && git -C wt commit -q --allow-empty -m t");
        let probe = |last: Option<Main>| Probe { repo: dir.clone(), last, tasks: vec![TaskProbe { id: "t".into(), folder: dir.join("wt"), conflicts: true, commits: true, checked: None }] };
        let first = look(vec![probe(None)]).remove(0);
        assert!(!first.moved && first.tasks.is_empty(), "{first:?}");
        assert_eq!(first.main.branch, "main");
        let still = look(vec![probe(Some(first.main.clone()))]).remove(0);
        assert!(!still.moved);
        sh(&dir, "git commit -q --allow-empty -m second");
        let moved = look(vec![probe(Some(first.main.clone()))]).remove(0);
        assert!(moved.moved);
        assert_eq!((moved.tasks[0].ahead, moved.tasks[0].commits.len()), (1, 1));
        assert!(moved.tasks[0].commits[0].ends_with(" second"), "{:?}", moved.tasks[0].commits);
        let elsewhere = Main { branch: "other".into(), head: first.main.head.clone() };
        assert!(!look(vec![probe(Some(elsewhere))])[0].moved, "another branch checked out isn't main moving");
        sh(&dir, "git -C wt checkout -q --detach");
        assert!(look(vec![probe(Some(first.main.clone()))])[0].tasks.is_empty(), "a task mid-rebase has no branch to check");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_conflict_is_told_once_until_its_files_or_merge_base_change() {
        let seen = |base: &str, files: &[&str]| SeenTask { id: "t".into(), base: base.into(), conflicts: files.iter().map(|f| f.to_string()).collect(), ..Default::default() };
        let Step::Tell { about } = conflict_step(&seen("b1", &["a"]), None, false) else { panic!("a new conflict is told") };
        let told = Sent { event: "main-conflicts".into(), message: 1, about: Some(about), at: 0.0 };
        assert_eq!(conflict_step(&seen("b1", &["a"]), Some(&told), false), Step::Nothing, "same files, same merge base");
        assert_eq!(conflict_step(&seen("b1", &["a", "b"]), Some(&told), true), Step::Nothing, "the last message still waits");
        assert!(matches!(conflict_step(&seen("b1", &["a", "b"]), Some(&told), false), Step::Tell { .. }), "new files, once it's taken");
        assert!(matches!(conflict_step(&seen("b2", &["a"]), Some(&told), false), Step::Tell { .. }), "it merged main, and main conflicts with it again");
        assert_eq!(conflict_step(&seen("b1", &[]), Some(&told), false), Step::Over);
        let over = Sent { about: None, ..told };
        assert_eq!(conflict_step(&seen("b1", &[]), Some(&over), false), Step::Nothing);
        assert!(matches!(conflict_step(&seen("b1", &["a"]), Some(&over), false), Step::Tell { .. }), "a conflict that went and came back is told");
    }

    #[test]
    fn main_moving_says_how_many_commits_and_shows_the_latest() {
        let seen = SeenTask { ahead: 22, commits: vec!["abc one".into(), "def two".into()], ..Default::default() };
        assert_eq!(moved_text("main", &seen), "main moved: 22 commits your branch hasn't merged yet.\nabc one\ndef two\nand 20 older");
        let one = SeenTask { ahead: 1, commits: vec!["abc one".into()], ..Default::default() };
        assert_eq!(moved_text("trunk", &one), "trunk moved: 1 commit your branch hasn't merged yet.\nabc one");
    }

    #[test]
    fn the_end_of_a_fetch_says_what_the_worktree_lacks_and_how_to_take_it() {
        let dir = scratch("heard");
        sh(&dir, "git init -q --bare -b main origin.git && git clone -q origin.git repo 2>/dev/null && cd repo && git checkout -q -b main && git commit -q --allow-empty -m one && git push -q -u origin main && git remote set-head origin main && git worktree add -q -b t ../t origin/main");
        let (repo, folder) = (dir.join("repo"), dir.join("t"));
        let said = |failed| main_heard(&repo, &folder, failed).text;
        assert!(said(None).starts_with("Origin's main is fetched and hasn't moved: your worktree has all of it, up to "), "{}", said(None));
        assert!(said(Some("no route to host.")).starts_with("Origin's main couldn't be fetched (no route to host), so it may have moved: carry on"), "{}", said(Some("no route to host.")));
        sh(&dir, "git clone -q origin.git other && cd other && git commit -q --allow-empty -m two && git commit -q --allow-empty -m three && git push -q origin main && git -C ../repo fetch -q");
        let heard = main_heard(&repo, &folder, None);
        let head = git(&repo, &["rev-parse", "origin/main"]).unwrap();
        assert_eq!(heard.head.as_deref(), Some(head.as_str()));
        assert_eq!(heard.text, format!("Origin's main is fetched: origin/main moved to {}, 2 commits your worktree doesn't have. Take them before your first edit or commit: `git merge --ff-only origin/main` while your branch has no commits of its own, else `git merge origin/main`.", &head[..8]));
        assert!(said(Some("away")).contains("couldn't be fetched (away), so it may have moved further. As last heard, origin/main moved to "), "{}", said(Some("away")));
        sh(&folder, "git merge -q --ff-only origin/main");
        assert!(said(None).contains("hasn't moved"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
