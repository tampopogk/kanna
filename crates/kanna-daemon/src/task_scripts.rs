use crate::desk_news::Merge;
use crate::origin;
use crate::tasks::git;
use crate::stamped::Stamped;
use std::fs;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub const TIMEOUT: u64 = 600;

pub const TIMEOUT_MAX: u64 = 86_400;

const TIMED_OUT: i32 = 142;

const BASE: &str = "kanna-base";

const RECORD: &str = "kanna-setup";

const TORN: &str = "kanna-teardown";

#[derive(Clone, Debug, PartialEq)]
pub struct Scripts {
    pub setup: Option<String>,
    pub teardown: Option<String>,
    pub timeout: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Task {
    pub id: String,
    pub name: Option<String>,
    pub repo: PathBuf,
    pub worktree: PathBuf,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Setup {
    Done,
    Failed(i32),
    Skipped(i32),
}

pub fn said(what: &str, code: i32, timeout: u64) -> String {
    match code {
        TIMED_OUT => format!("{what} timed out after {timeout}s"),
        code => format!("{what} failed (exit {code})"),
    }
}

fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

thread_local! {
    static DIRS: Stamped<Option<PathBuf>> = Stamped::default();
    static HEADS: Stamped<Option<String>> = Stamped::default();
    static SETUPS: Stamped<Option<Setup>> = Stamped::default();
    static TEARDOWNS: Stamped<Option<i32>> = Stamped::default();
}

fn marked_dir(root: &Path, marker: &Path) -> Option<PathBuf> {
    if marker.is_dir() {
        return Some(marker.to_path_buf());
    }
    let text = fs::metadata(marker).ok().filter(|m| m.len() <= 4096).and_then(|_| fs::read_to_string(marker).ok())?;
    Some(root.join(text.lines().next()?.strip_prefix("gitdir:")?.trim()))
}

pub fn own_dir(worktree: &Path) -> Option<PathBuf> {
    let marker = worktree.join(".git");
    let dir = DIRS.with(|dirs| dirs.get(&marker, || marked_dir(worktree, &marker)))?;
    dir.is_dir().then_some(dir)
}

pub fn git_dir(worktree: &Path) -> Option<PathBuf> {
    own_dir(worktree).or_else(|| own_dir(worktree.ancestors().skip(1).find(|dir| dir.join(".git").exists())?))
}

pub fn branch_in(dir: &Path) -> Option<String> {
    let head = dir.join("HEAD");
    HEADS.with(|heads| heads.get(&head, || fs::read_to_string(&head).ok()?.trim().strip_prefix("ref: refs/heads/").map(String::from)))
}

pub fn is_linked(worktree: &Path) -> bool {
    git_dir(worktree).is_some_and(|own| own.join("commondir").is_file())
}

pub fn record_base(worktree: &Path) {
    let Some(dir) = git_dir(worktree) else { return };
    let base = git(worktree, &["rev-parse", "--verify", "--quiet", "HEAD"]).unwrap_or_default();
    let _ = fs::write(dir.join(BASE), format!("{base}\n"));
}

pub fn set_base(worktree: &Path, base: &str) {
    if let Some(dir) = git_dir(worktree) {
        let _ = fs::write(dir.join(BASE), format!("{base}\n"));
    }
}

pub fn base(worktree: &Path) -> Option<String> {
    fs::read_to_string(git_dir(worktree)?.join(BASE)).ok().map(|b| b.trim().to_string())
}

pub fn merged(repo: &Path, worktree: &Path) -> bool {
    if !worktree.is_dir() || worktree == repo {
        return false;
    }
    let Ok(tip) = git(worktree, &["rev-parse", "--verify", "--quiet", "HEAD"]) else { return false };
    let moved = match base(worktree).filter(|base| !base.is_empty()) {
        Some(base) => base != tip,
        None => git(worktree, &["reflog", "show", "--format=%gs", "HEAD"]).is_ok_and(|log| log.lines().any(|line| line.starts_with("commit"))),
    };
    moved && origin::contains(repo, &tip, &origin::head_of(repo))
}

pub fn ended_at(worktree: &Path) -> Option<(String, String)> {
    let branch = git(worktree, &["branch", "--show-current"]).ok().filter(|b| !b.is_empty())?;
    let tip = git(worktree, &["rev-parse", "--verify", "--quiet", "HEAD"]).ok()?;
    (base(worktree).as_deref() != Some(tip.as_str())).then_some((branch, tip))
}

pub fn setup_record(worktree: &Path) -> Option<PathBuf> {
    git_dir(worktree).map(|dir| dir.join(RECORD))
}

pub fn setup(worktree: &Path) -> Option<Setup> {
    let record = setup_record(worktree)?;
    SETUPS.with(|setups| setups.get(&record, || read_setup(&record)))
}

pub fn read_setup(record: &Path) -> Option<Setup> {
    let text = fs::read_to_string(record).ok()?;
    let mut words = text.split_whitespace();
    let code: i32 = words.next()?.parse().ok()?;
    Some(match (code, words.next()) {
        (0, _) => Setup::Done,
        (code, Some("started")) => Setup::Skipped(code),
        (code, _) => Setup::Failed(code),
    })
}

pub fn started_anyway(worktree: &Path, code: i32) {
    if let Some(record) = setup_record(worktree) {
        let _ = fs::write(record, format!("{code} started\n"));
    }
}

pub fn forget_setup(worktree: &Path) {
    if let Some(record) = setup_record(worktree) {
        let _ = fs::remove_file(record);
    }
    if base(worktree).is_none() {
        record_base(worktree);
    }
}

pub fn teardown_record(worktree: &Path) -> Option<PathBuf> {
    git_dir(worktree).map(|dir| dir.join(TORN))
}

pub fn torn_down(worktree: &Path) -> Option<i32> {
    let record = teardown_record(worktree)?;
    TEARDOWNS.with(|teardowns| teardowns.get(&record, || fs::read_to_string(&record).ok()?.trim().parse().ok()))
}

pub fn forget_teardown(worktree: &Path) {
    if let Some(record) = teardown_record(worktree) {
        let _ = fs::remove_file(record);
    }
}

pub fn needs_setup(worktree: &Path) -> bool {
    base(worktree).is_some() && setup(worktree).is_none()
}

impl Task {
    pub fn vars(&self, branch: &str) -> Vec<(&'static str, String)> {
        let text = |path: &Path| path.to_string_lossy().to_string();
        vec![
            ("KANNA_TASK", self.id.clone()),
            ("KANNA_TASK_NAME", self.name.clone().unwrap_or_default()),
            ("KANNA_REPO", text(&self.repo)),
            ("KANNA_WORKTREE", text(&self.worktree)),
            ("KANNA_BRANCH", branch.to_string()),
            ("KANNA_BASE", base(&self.worktree).unwrap_or_default()),
        ]
    }

    pub fn branch(&self) -> String {
        git(&self.worktree, &["branch", "--show-current"]).unwrap_or_default()
    }

    pub fn setup_command(&self, setup: &str, timeout: u64, then: Option<&str>) -> Option<String> {
        let command = self.terminal_command("setup", "Setting up", setup, &setup_record(&self.worktree)?, timeout);
        Some(match then {
            Some(then) => format!("{command}; printf '\\n'; {then}"),
            None => command,
        })
    }

    pub fn teardown_command(&self, teardown: &str, timeout: u64) -> Option<String> {
        Some(self.terminal_command("teardown", "Tearing down", teardown, &teardown_record(&self.worktree)?, timeout))
    }

    fn terminal_command(&self, what: &str, doing: &str, script: &str, record: &Path, timeout: u64) -> String {
        let vars: Vec<String> = self.vars(&self.branch()).into_iter().map(|(k, v)| format!("{k}={}", quote(&v))).collect();
        let failed = format!("if [ \"$kanna_run\" -eq {TIMED_OUT} ]; then printf '\\n{what} timed out after {timeout}s\\n'; else printf '\\n{what} failed (exit %s)\\n' \"$kanna_run\"; fi; exit \"$kanna_run\"");
        format!(
            "printf '{doing}: %s\\n\\n' {shown}; {vars} perl -e 'alarm shift; exec @ARGV' {timeout} \"${{SHELL:-/bin/zsh}}\" -lc {shown}; kanna_run=$?; printf '%s\\n' \"$kanna_run\" > {record}; if [ \"$kanna_run\" -ne 0 ]; then {failed}; fi",
            shown = quote(script),
            vars = vars.join(" "),
            record = quote(&record.to_string_lossy()),
        )
    }
}

pub fn stage_command<K: std::fmt::Display>(vars: &[(K, String)], command: &str, timeout: u64, log: &Path, exit: &Path) -> String {
    let vars: Vec<String> = vars.iter().map(|(k, v)| format!("{k}={}", quote(v))).collect();
    let exit = exit.to_string_lossy();
    format!(
        "printf 'Running: %s\\n\\n' {shown}; {{ {vars} perl -e 'alarm shift; exec @ARGV' {timeout} \"${{SHELL:-/bin/zsh}}\" -lc {shown}; printf '%s\\n' \"$?\" > {part}; }} 2>&1 | tee {log}; mv {part} {exit}",
        shown = quote(command),
        vars = vars.join(" "),
        part = quote(&format!("{exit}.part")),
        exit = quote(&exit),
        log = quote(&log.to_string_lossy()),
    )
}

pub fn timed_out(code: i32) -> bool {
    code == TIMED_OUT
}

pub fn run(command: &str, cwd: &Path, vars: &[(&str, String)], timeout: Duration) -> Result<i32, String> {
    let shell = std::env::var("SHELL").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/bin/zsh".into());
    let mut cmd = Command::new(shell);
    cmd.args(["-lc", command]).current_dir(cwd).stdin(Stdio::null()).process_group(0);
    for (key, value) in vars {
        cmd.env(key, value);
    }
    unsafe {
        cmd.pre_exec(|| {
            let mut none: libc::sigset_t = std::mem::zeroed();
            libc::sigemptyset(&mut none);
            libc::pthread_sigmask(libc::SIG_SETMASK, &none, std::ptr::null_mut());
            Ok(())
        });
    }
    let mut child = cmd.spawn().map_err(|e| format!("can't run it: {e}"))?;
    let by = Instant::now() + timeout;
    loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            return Ok(status.code().unwrap_or_else(|| 128 + status.signal().unwrap_or(0)));
        }
        if Instant::now() >= by {
            let _ = Command::new("kill").args(["-KILL", &format!("-{}", child.id())]).status();
            let _ = child.wait();
            return Ok(TIMED_OUT);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

pub fn merge(repo: &Path, worktree: &Path) -> Merge {
    if !worktree.is_dir() || !is_linked(worktree) {
        return Merge::Unknown;
    }
    let into = origin::main_of(repo).map_or_else(|| "HEAD".into(), |main| main.branch);
    if merged(repo, worktree) { Merge::Into(into) } else { Merge::Not(into) }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Cleanup {
    Removed { branch: String },
    Kept(String),
}

pub fn clean_up(repo: &Path, worktree: &Path) -> Cleanup {
    let kept = |why: String| Cleanup::Kept(why);
    if !worktree.is_dir() {
        return kept("its worktree is gone".into());
    }
    if !is_linked(worktree) {
        return kept(format!("{} isn't a task's worktree", worktree.display()));
    }
    let branch = git(worktree, &["branch", "--show-current"]).unwrap_or_default();
    if branch.is_empty() {
        return kept("it isn't on a branch".into());
    }
    match git(worktree, &["status", "--porcelain"]) {
        Ok(changes) if changes.is_empty() => {}
        Ok(_) => return kept("it has changes".into()),
        Err(error) => return kept(format!("git status failed: {error}")),
    }
    let main = origin::main_of(repo);
    if !origin::contains(repo, &format!("refs/heads/{branch}"), main.as_ref().map_or("HEAD", |main| &main.head)) {
        let head = main.map_or_else(|| "HEAD".into(), |main| main.branch);
        return kept(format!("{branch} isn't merged into {head}"));
    }
    if let Err(error) = git(repo, &["worktree", "remove", &worktree.to_string_lossy()]) {
        return kept(format!("git worktree remove failed: {error}"));
    }
    if let Err(error) = git(repo, &["branch", "-D", &branch]) {
        return kept(format!("removed the worktree, but git branch -D {branch} failed: {error}"));
    }
    Cleanup::Removed { branch }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn sh(dir: &Path, script: &str) {
        let ok = Command::new("sh").arg("-c").arg(script).current_dir(dir).status().unwrap().success();
        assert!(ok, "{script}");
    }

    fn repo(name: &str) -> (PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!("kanna-scripts-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let repo = dir.join("repo");
        fs::create_dir_all(&repo).unwrap();
        let repo = fs::canonicalize(&repo).unwrap();
        sh(&repo, "git init -q -b main && printf 'target\\n' > .gitignore && git add .gitignore && git -c user.email=e@e -c user.name=e commit -q -m first");
        let (folder, _) = crate::tasks::make_worktree(&repo, "task-1dfb12c2", None).unwrap();
        (fs::canonicalize(dir).unwrap(), PathBuf::from(folder))
    }

    #[test]
    fn a_worktrees_git_folder_is_found_without_running_git() {
        let (dir, worktree) = repo("gitdir");
        let repo = dir.join("repo");
        fs::create_dir_all(worktree.join("src/deep")).unwrap();
        let canonical = |p: PathBuf| fs::canonicalize(p).unwrap();
        for folder in [&repo, &worktree, &worktree.join("src/deep")] {
            let asked = git(folder, &["rev-parse", "--absolute-git-dir"]).unwrap();
            assert_eq!(canonical(git_dir(folder).unwrap()), canonical(PathBuf::from(asked)), "{}", folder.display());
        }
        assert!(is_linked(&worktree) && !is_linked(&repo));
        assert_eq!(git_dir(Path::new("/")), None);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_merged_worktree_goes_with_its_branch_and_a_target_link_goes_as_a_link_only() {
        let (dir, worktree) = repo("linked");
        let repo = dir.join("repo");
        let elsewhere = dir.join("volume/builds");
        fs::create_dir_all(&elsewhere).unwrap();
        fs::write(elsewhere.join("kanna"), "built").unwrap();
        symlink(&elsewhere, worktree.join("target")).unwrap();
        let branch = git(&worktree, &["branch", "--show-current"]).unwrap();
        assert_eq!(clean_up(&repo, &worktree), Cleanup::Removed { branch: branch.clone() });
        assert!(!worktree.exists(), "the worktree is removed");
        assert_eq!(fs::read_to_string(elsewhere.join("kanna")).unwrap(), "built", "what its target links to is the repo's teardown's to remove");
        assert!(git(&repo, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{branch}")]).is_err(), "the branch is deleted");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_task_s_merge_names_the_checked_out_branch() {
        let (dir, worktree) = repo("merge");
        let repo = dir.join("repo");
        assert_eq!(merge(&repo, &worktree), Merge::Not("main".into()), "a branch with no commits of its own isn't merged");
        sh(&worktree, "git -c user.email=e@e -c user.name=e commit -q --allow-empty -m work");
        assert_eq!(merge(&repo, &worktree), Merge::Not("main".into()));
        let branch = git(&worktree, &["branch", "--show-current"]).unwrap();
        sh(&repo, &format!("git merge -q --ff-only {branch}"));
        assert_eq!(merge(&repo, &worktree), Merge::Into("main".into()));
        assert_eq!(merge(&repo, &repo), Merge::Unknown, "the main checkout is no task's");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_unmerged_or_changed_worktree_is_kept_and_says_why() {
        let (dir, worktree) = repo("kept");
        let repo = dir.join("repo");
        fs::write(worktree.join("notes.txt"), "work").unwrap();
        assert_eq!(clean_up(&repo, &worktree), Cleanup::Kept("it has changes".into()));
        sh(&worktree, "git add notes.txt && git -c user.email=e@e -c user.name=e commit -q -m work");
        let branch = git(&worktree, &["branch", "--show-current"]).unwrap();
        assert_eq!(clean_up(&repo, &worktree), Cleanup::Kept(format!("{branch} isn't merged into main")));
        assert!(worktree.join("notes.txt").is_file());
        sh(&repo, &format!("git merge -q --ff-only {branch}"));
        assert!(matches!(clean_up(&repo, &worktree), Cleanup::Removed { .. }));
        assert_eq!(clean_up(&repo, &worktree), Cleanup::Kept("its worktree is gone".into()));
        assert_eq!(clean_up(&repo, &repo), Cleanup::Kept(format!("{} isn't a task's worktree", repo.display())), "the main checkout is never removed");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_worktree_is_merged_once_its_own_commits_are_in_main() {
        let (dir, worktree) = repo("merged");
        let repo = dir.join("repo");
        assert!(!merged(&repo, &worktree), "a worktree with no commit of its own is still at main, and isn't finished");
        sh(&worktree, "echo work > notes.txt && git add notes.txt && git -c user.email=e@e -c user.name=e commit -q -m work");
        assert!(!merged(&repo, &worktree), "its commit isn't in main yet");
        let branch = git(&worktree, &["branch", "--show-current"]).unwrap();
        sh(&repo, &format!("git -c user.email=e@e -c user.name=e merge -q --no-ff -m merged {branch}"));
        assert!(merged(&repo, &worktree));
        sh(&worktree, "echo more >> notes.txt && git -c user.email=e@e -c user.name=e commit -qam more");
        assert!(!merged(&repo, &worktree), "a commit beyond main");
        sh(&repo, &format!("git -c user.email=e@e -c user.name=e merge -q --no-ff -m again {branch}"));
        fs::remove_file(git_dir(&worktree).unwrap().join(BASE)).unwrap();
        assert!(merged(&repo, &worktree), "without a recorded base, its reflog says it has commits of its own");
        assert!(!merged(&repo, &repo) && !merged(&repo, &dir.join("gone")));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn setup_runs_with_the_tasks_details_and_records_how_it_went() {
        let (dir, worktree) = repo("setup");
        let task = Task { id: "t7".into(), name: Some("Seven's".into()), repo: dir.join("repo"), worktree: worktree.clone() };
        assert!(needs_setup(&worktree), "a new worktree is set up once");
        let command = task.setup_command("env | grep ^KANNA_ | sort > seen", 5, Some("echo agent")).unwrap();
        let out = Command::new("sh").arg("-c").arg(&command).current_dir(&worktree).env("SHELL", "/bin/sh").output().unwrap();
        assert!(String::from_utf8_lossy(&out.stdout).ends_with("agent\n"), "{out:?}");
        let seen = fs::read_to_string(worktree.join("seen")).unwrap();
        assert!(seen.contains("KANNA_TASK=t7\n") && seen.contains("KANNA_TASK_NAME=Seven's\n"), "{seen}");
        assert!(seen.contains(&format!("KANNA_WORKTREE={}\n", worktree.display())), "{seen}");
        assert!(seen.contains(&format!("KANNA_BASE={}\n", git(&worktree, &["rev-parse", "HEAD"]).unwrap())), "{seen}");
        assert_eq!(setup(&worktree), Some(Setup::Done));
        assert!(!needs_setup(&worktree));
        forget_setup(&worktree);
        let command = task.setup_command("exit 3", 5, Some("echo agent")).unwrap();
        let out = Command::new("sh").arg("-c").arg(&command).current_dir(&worktree).env("SHELL", "/bin/sh").output().unwrap();
        assert_eq!(out.status.code(), Some(3));
        assert!(String::from_utf8_lossy(&out.stdout).contains("setup failed (exit 3)"), "{out:?}");
        assert_eq!(setup(&worktree), Some(Setup::Failed(3)));
        started_anyway(&worktree, 3);
        assert_eq!(setup(&worktree), Some(Setup::Skipped(3)));
        forget_setup(&worktree);
        let command = task.setup_command("sleep 5", 1, None).unwrap();
        let out = Command::new("sh").arg("-c").arg(&command).current_dir(&worktree).env("SHELL", "/bin/sh").output().unwrap();
        assert!(String::from_utf8_lossy(&out.stdout).contains("setup timed out after 1s"), "{out:?}");
        let command = task.teardown_command("echo \"$KANNA_TASK\" > torn; exit 2", 5).unwrap();
        let out = Command::new("sh").arg("-c").arg(&command).current_dir(&worktree).env("SHELL", "/bin/sh").output().unwrap();
        assert_eq!(out.status.code(), Some(2));
        assert!(String::from_utf8_lossy(&out.stdout).contains("teardown failed (exit 2)"), "{out:?}");
        assert_eq!(fs::read_to_string(worktree.join("torn")).unwrap(), "t7\n");
        assert_eq!(torn_down(&worktree), Some(2));
        forget_teardown(&worktree);
        assert_eq!(torn_down(&worktree), None);
        assert_eq!(run("echo hi; exit 4", &worktree, &[], Duration::from_secs(5)), Ok(4));
        assert_eq!(run("sleep 5", &worktree, &[], Duration::from_millis(300)), Ok(TIMED_OUT));
        fs::remove_dir_all(&dir).unwrap();
    }
}
