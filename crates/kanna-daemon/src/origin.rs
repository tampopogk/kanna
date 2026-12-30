use crate::agent_programs::Lookup;
use crate::tasks::git;
use std::io::Read;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const STAND_IN: &str = "refs/kanna/stand-in";

const STAND_IN_FROM: &str = "refs/kanna/stand-in-from";

const REMOTE: &str = "refs/remotes/origin";

const SILENT: Duration = Duration::from_secs(60);

const HOOK_SILENT: Duration = Duration::from_secs(600);

const LOOK_EVERY: Duration = Duration::from_millis(20);

const WORDS: usize = 500;

#[derive(Clone, Debug, PartialEq)]
pub struct Main {
    pub branch: String,
    pub head: String,
    pub refname: String,
}

impl Main {
    pub fn from_origin(&self) -> bool {
        !self.refname.starts_with("refs/heads/")
    }

    pub fn merge_name(&self) -> String {
        match self.refname.strip_prefix("refs/remotes/").or_else(|| self.refname.strip_prefix("refs/heads/")) {
            Some(name) => name.to_string(),
            None => self.refname.clone(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Refs {
    named: Option<String>,
    origin: Option<(String, String)>,
    stand_in: Option<String>,
}

impl Refs {
    fn read(repo: &Path) -> Refs {
        let listed = git(repo, &["for-each-ref", "--format=%(refname)%09%(objectname)%09%(symref)", STAND_IN, &format!("{REMOTE}/HEAD"), &format!("{REMOTE}/main"), &format!("{REMOTE}/master")]).unwrap_or_default();
        let mut refs = Refs::default();
        let mut heads = vec![];
        for line in listed.lines() {
            let mut fields = line.split('\t');
            let (Some(name), Some(commit)) = (fields.next(), fields.next()) else { continue };
            match name.strip_prefix(REMOTE).map(|n| n.trim_start_matches('/')) {
                None => refs.stand_in = Some(commit.to_string()),
                Some("HEAD") => {
                    refs.named = fields.next().and_then(|to| to.strip_prefix(REMOTE)).map(|n| n.trim_start_matches('/').to_string()).filter(|n| !n.is_empty());
                    heads.extend(refs.named.clone().map(|n| (n, commit.to_string())));
                }
                Some(branch) => heads.push((branch.to_string(), commit.to_string())),
            }
        }
        refs.origin = match &refs.named {
            Some(named) => heads.iter().find(|(branch, _)| branch == named).cloned(),
            None => ["main", "master"].iter().find_map(|name| heads.iter().find(|(branch, _)| branch == name).cloned()),
        };
        refs
    }
}

pub fn contains(repo: &Path, ancestor: &str, of: &str) -> bool {
    git(repo, &["merge-base", "--is-ancestor", ancestor, of]).is_ok()
}

pub fn heard(repo: &Path) -> Option<Main> {
    let (branch, head) = Refs::read(repo).origin?;
    let refname = format!("{REMOTE}/{branch}");
    Some(Main { branch, head, refname })
}

pub fn stand_in(repo: &Path) -> Option<String> {
    git(repo, &["rev-parse", "--verify", "--quiet", STAND_IN]).ok()
}

#[derive(Clone, Debug, PartialEq)]
pub enum Standing {
    Settled,
    Ahead,
    Apart { theirs: String, conflicts: Vec<String> },
    Rewritten { theirs: String },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Owed {
    pub head: String,
    pub landings: Vec<String>,
    pub standing: Standing,
}

pub fn stand_in_at(repo: &Path, tip: &str) -> Result<(), String> {
    if stand_in(repo).is_none() {
        let from = heard(repo).ok_or("origin's main isn't known")?;
        git(repo, &["update-ref", STAND_IN_FROM, &from.head])?;
    }
    git(repo, &["update-ref", "--create-reflog", STAND_IN, tip]).map(|_| ())
}

pub fn survey(repo: &Path) -> Option<Owed> {
    let head = stand_in(repo)?;
    let theirs = heard(repo)?.head;
    let owed = |standing| {
        let landings = git(repo, &["rev-list", "--first-parent", &format!("{theirs}..{head}")]).unwrap_or_default().lines().map(String::from).collect();
        Some(Owed { head: head.clone(), landings, standing })
    };
    if contains(repo, &head, &theirs) {
        for name in [STAND_IN, STAND_IN_FROM] {
            if let Err(error) = git(repo, &["update-ref", "-d", name]) {
                log!("kanna-daemon: can't drop {name} in {}: {error}", repo.display());
            }
        }
        return Some(Owed { head, landings: vec![], standing: Standing::Settled });
    }
    if git(repo, &["rev-parse", "--verify", "--quiet", STAND_IN_FROM]).is_ok_and(|from| !contains(repo, &from, &theirs)) {
        return owed(Standing::Rewritten { theirs: theirs.clone() });
    }
    if let Err(error) = git(repo, &["update-ref", STAND_IN_FROM, &theirs]) {
        log!("kanna-daemon: can't record origin's main in {}: {error}", repo.display());
    }
    if contains(repo, &theirs, &head) {
        return owed(Standing::Ahead);
    }
    match crate::task_events::conflicts(repo, &head, &theirs) {
        Ok(conflicts) => owed(Standing::Apart { theirs: theirs.clone(), conflicts }),
        Err(error) => {
            log!("kanna-daemon: can't merge {}'s two mains to compare them: {error}", repo.display());
            owed(Standing::Apart { theirs: theirs.clone(), conflicts: vec![] })
        }
    }
}

pub fn main_of(repo: &Path) -> Option<Main> {
    let refs = Refs::read(repo);
    if let Some((branch, head)) = refs.origin {
        return Some(match refs.stand_in.filter(|owed| !contains(repo, owed, &head)) {
            Some(owed) => Main { branch, head: owed, refname: STAND_IN.into() },
            None => Main { refname: format!("{REMOTE}/{branch}"), branch, head },
        });
    }
    let branch = git(repo, &["branch", "--show-current"]).ok().filter(|b| !b.is_empty())?;
    let head = git(repo, &["rev-parse", "--verify", "--quiet", "HEAD"]).ok()?;
    Some(Main { refname: format!("refs/heads/{branch}"), branch, head })
}

pub fn head_of(repo: &Path) -> String {
    main_of(repo).map_or_else(|| "HEAD".into(), |main| main.head)
}

pub fn has_origin(repo: &Path) -> bool {
    git(repo, &["remote", "get-url", "origin"]).is_ok()
}

#[derive(Clone, Debug, PartialEq)]
pub enum Fetched {
    At(Main),
    NoMain,
    Away(String),
    Refused(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Pushed {
    Taken,
    Moved,
    Away(String),
    Refused(String),
}

struct Said {
    ok: bool,
    out: String,
    err: String,
}

enum Ran {
    Said(Said),
    Silent(String),
}

#[derive(Clone, Default)]
pub struct Remote {
    programs: Option<Lookup>,
    silent: Option<Duration>,
}

impl Remote {
    pub fn new(programs: Lookup) -> Remote {
        Remote { programs: Some(programs), silent: None }
    }

    fn command(&self, repo: &Path) -> Command {
        let found = self.programs.as_ref().map(|programs| programs.command("git", Some(repo)));
        let mut command = match found {
            Some(Ok(command)) => command,
            Some(Err(why)) => {
                log!("kanna-daemon: runs the daemon's own git for {}: {why}", repo.display());
                Command::new("git")
            }
            None => Command::new("git"),
        };
        command.env("GIT_TERMINAL_PROMPT", "0").env("SSH_ASKPASS_REQUIRE", "never").env("LC_ALL", "C").env_remove("GIT_ASKPASS").env_remove("SSH_ASKPASS").env_remove("GIT_DIR").env_remove("GIT_WORK_TREE").env_remove("GIT_INDEX_FILE");
        command.arg("-C").arg(repo);
        command
    }

    fn run(&self, repo: &Path, args: &[&str], silent: Duration) -> Ran {
        let limit = self.silent.unwrap_or(silent);
        let mut command = self.command(repo);
        command.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        unsafe {
            command.pre_exec(|| match libc::setsid() {
                -1 => Err(std::io::Error::last_os_error()),
                _ => Ok(()),
            });
        }
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(error) => return Ran::Said(Said { ok: false, out: String::new(), err: format!("fatal: can't run git: {error}") }),
        };
        let heard = Arc::new(Mutex::new(Instant::now()));
        let out = child.stdout.take().map(|pipe| listen(pipe, heard.clone()));
        let err = child.stderr.take().map(|pipe| listen(pipe, heard.clone()));
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break Some(status),
                Ok(None) => {}
                Err(_) => break None,
            }
            if heard.lock().is_ok_and(|at| at.elapsed() > limit) {
                unsafe { libc::kill(-(child.id() as i32), libc::SIGKILL) };
                let _ = child.wait();
                return Ran::Silent(format!("nothing from origin within {} s", limit.as_secs_f64()));
            }
            std::thread::sleep(LOOK_EVERY);
        };
        let read = |said: Option<Arc<Mutex<Heard>>>| said.map(|said| finished(&said)).unwrap_or_default();
        Ran::Said(Said { ok: status.is_some_and(|s| s.success()), out: read(out), err: read(err) })
    }

    pub fn put_ref(&self, repo: &Path, tip: &str, refname: &str) -> Result<(), String> {
        let hooked = git_path(repo, "hooks/pre-push").is_some_and(|hook| hook.is_file());
        self.done_within(repo, &["push", "--porcelain", "--no-follow-tags", "--recurse-submodules=no", "origin", &format!("+{tip}:{refname}")], if hooked { HOOK_SILENT } else { SILENT })
    }

    pub fn take_ref(&self, repo: &Path, refname: &str, into: &str) -> Result<(), String> {
        self.done(repo, &["fetch", "--no-tags", "--no-write-fetch-head", "--no-recurse-submodules", "origin", &format!("+{refname}:{into}")])
    }

    pub fn drop_ref(&self, repo: &Path, refname: &str) -> Result<(), String> {
        self.done(repo, &["push", "--porcelain", "--no-verify", "origin", &format!(":{refname}")])
    }

    fn done(&self, repo: &Path, args: &[&str]) -> Result<(), String> {
        self.done_within(repo, args, SILENT)
    }

    fn done_within(&self, repo: &Path, args: &[&str], silent: Duration) -> Result<(), String> {
        match self.run(repo, args, silent) {
            Ran::Silent(why) => Err(why),
            Ran::Said(said) if said.ok => Ok(()),
            Ran::Said(said) => Err(words(&said.err, "origin refused it")),
        }
    }

    fn named(&self, repo: &Path) -> Result<Option<String>, Fetched> {
        match self.run(repo, &["ls-remote", "--symref", "origin", "HEAD"], SILENT) {
            Ran::Silent(why) => Err(Fetched::Away(why)),
            Ran::Said(said) if !said.ok => Err(unanswered(&said.err)),
            Ran::Said(said) => {
                let head = said.out.lines().any(|line| line.ends_with("\tHEAD") && !line.starts_with("ref: "));
                let named = said.out.lines().find_map(|line| line.strip_prefix("ref: refs/heads/")?.strip_suffix("\tHEAD")).map(String::from);
                Ok(named.filter(|_| head))
            }
        }
    }

    pub fn fetch(&self, repo: &Path) -> Fetched {
        if let Some(main) = heard(repo) {
            match self.fetch_branch(repo, &main.branch) {
                Fetched::NoMain => {}
                fetched => return fetched,
            }
        }
        let branch = match self.named(repo) {
            Ok(Some(branch)) => branch,
            Ok(None) => return Fetched::NoMain,
            Err(fetched) => return fetched,
        };
        let fetched = self.fetch_branch(repo, &branch);
        if matches!(fetched, Fetched::At(_)) {
            if let Err(error) = git(repo, &["symbolic-ref", &format!("{REMOTE}/HEAD"), &format!("{REMOTE}/{branch}")]) {
                log!("kanna-daemon: can't record {}'s default branch: {error}", repo.display());
            }
        }
        fetched
    }

    fn fetch_branch(&self, repo: &Path, branch: &str) -> Fetched {
        let refname = format!("{REMOTE}/{branch}");
        match self.run(repo, &["fetch", "--no-tags", "--no-write-fetch-head", "--no-recurse-submodules", "--progress", "origin", &format!("+refs/heads/{branch}:{refname}")], SILENT) {
            Ran::Silent(why) => Fetched::Away(why),
            Ran::Said(said) if said.ok => match git(repo, &["rev-parse", "--verify", &refname]) {
                Ok(head) => Fetched::At(Main { branch: branch.into(), head, refname }),
                Err(why) => Fetched::Refused(why),
            },
            Ran::Said(said) if said.err.contains("couldn't find remote ref") => Fetched::NoMain,
            Ran::Said(said) => unanswered(&said.err),
        }
    }

    pub fn push(&self, repo: &Path, tip: &str, branch: &str) -> Pushed {
        let hooked = git_path(repo, "hooks/pre-push").is_some_and(|hook| hook.is_file());
        let ran = self.run(repo, &["push", "--porcelain", "--progress", "--no-follow-tags", "--recurse-submodules=no", "origin", &format!("{tip}:refs/heads/{branch}")], if hooked { HOOK_SILENT } else { SILENT });
        let pushed = match ran {
            Ran::Silent(why) => return Pushed::Away(why),
            Ran::Said(said) => answer(&said, branch),
        };
        match pushed {
            Pushed::Taken => {
                if !heard(repo).is_some_and(|main| main.head == tip) {
                    if let Err(error) = git(repo, &["update-ref", &format!("{REMOTE}/{branch}"), tip]) {
                        log!("kanna-daemon: {} has {tip} on origin, but can't record it: {error}", repo.display());
                    }
                }
                Pushed::Taken
            }
            Pushed::Moved => match self.fetch(repo) {
                Fetched::At(main) if contains(repo, tip, &main.head) => Pushed::Taken,
                Fetched::At(_) | Fetched::NoMain => Pushed::Moved,
                Fetched::Away(why) => Pushed::Away(why),
                Fetched::Refused(why) => Pushed::Refused(why),
            },
            other => other,
        }
    }
}

fn git_path(repo: &Path, name: &str) -> Option<std::path::PathBuf> {
    git(repo, &["rev-parse", "--path-format=absolute", "--git-path", name]).ok().map(Into::into)
}

#[derive(Default)]
struct Heard {
    bytes: Vec<u8>,
    over: bool,
}

fn listen(mut pipe: impl Read + Send + 'static, at: Arc<Mutex<Instant>>) -> Arc<Mutex<Heard>> {
    let heard = Arc::new(Mutex::new(Heard::default()));
    let into = heard.clone();
    std::thread::spawn(move || {
        let mut buffer = [0u8; 4096];
        while let Ok(n @ 1..) = pipe.read(&mut buffer) {
            if let (Ok(mut heard), Ok(mut at)) = (into.lock(), at.lock()) {
                heard.bytes.extend_from_slice(&buffer[..n]);
                *at = Instant::now();
            }
        }
        if let Ok(mut heard) = into.lock() {
            heard.over = true;
        }
    });
    heard
}

fn finished(heard: &Mutex<Heard>) -> String {
    let by = Instant::now() + Duration::from_secs(2);
    loop {
        if let Ok(heard) = heard.lock() {
            if heard.over || Instant::now() >= by {
                return String::from_utf8_lossy(&heard.bytes).into_owned();
            }
        }
        std::thread::sleep(LOOK_EVERY);
    }
}

fn answer(said: &Said, branch: &str) -> Pushed {
    let to = format!(":refs/heads/{branch}\t");
    let line = said.out.lines().find(|line| line.contains(&to));
    match line.and_then(|line| line.split_once(&to)).map(|(from, summary)| (from.starts_with('!'), summary)) {
        Some((false, _)) if said.ok => Pushed::Taken,
        Some((true, summary)) => match summary {
            _ if summary.contains("(fetch first)") || summary.contains("(non-fast-forward)") || summary.contains("cannot lock ref") || summary.contains("failed to update ref") => Pushed::Moved,
            _ if summary.starts_with("[remote failure]") => Pushed::Away(words(&said.err, summary)),
            _ => Pushed::Refused(words(&said.err, summary)),
        },
        _ => match away(&said.err) {
            true => Pushed::Away(words(&said.err, "origin gave no answer")),
            false => Pushed::Refused(words(&said.err, "origin gave no reason")),
        },
    }
}

fn unanswered(err: &str) -> Fetched {
    match away(err) {
        true => Fetched::Away(words(err, "origin gave no answer")),
        false => Fetched::Refused(words(err, "origin gave no reason")),
    }
}

fn away(err: &str) -> bool {
    const SIGNS: [&str; 22] = [
        "could not resolve host",
        "couldn't connect",
        "could not connect",
        "failed to connect",
        "connection refused",
        "connection timed out",
        "connection reset",
        "connection closed",
        "connection was",
        "operation timed out",
        "timeout was reached",
        "network is unreachable",
        "network is down",
        "no route to host",
        "unexpected disconnect",
        "hung up unexpectedly",
        "early eof",
        "empty reply from server",
        "ssl_error_syscall",
        "returned error: 5",
        "returned error: 429",
        "internal server error",
    ];
    let err = err.to_lowercase();
    SIGNS.iter().any(|sign| err.contains(sign))
}

fn words(err: &str, otherwise: &str) -> String {
    let lines: Vec<&str> = err.lines().map(|line| line.rsplit('\r').next().unwrap_or(line).trim()).collect();
    let remote: Vec<&str> = lines.iter().filter_map(|line| line.strip_prefix("remote:")).map(str::trim).filter(|line| !line.is_empty() && !progress(line)).collect();
    let own = || lines.iter().filter(|line| !line.is_empty() && !line.starts_with("remote:") && !line.starts_with("To ") && !line.starts_with("error: failed to push") && !line.starts_with("hint:") && !progress(line)).copied().collect::<Vec<&str>>();
    let said = if remote.is_empty() { own() } else { remote };
    let said = said.join(" ").split(' ').map(crate::session::clone::without_secret).collect::<Vec<_>>().join(" ");
    match said.is_empty() {
        true => otherwise.to_string(),
        false => said.chars().take(WORDS).collect(),
    }
}

fn progress(line: &str) -> bool {
    ["Enumerating objects", "Counting objects", "Compressing objects", "Writing objects", "Receiving objects", "Resolving deltas", "Unpacking objects", "Delta compression", "Total "].iter().any(|start| line.starts_with(start))
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::process::Command;

    pub fn sh(dir: &Path, script: &str) -> String {
        let out = Command::new("/bin/sh").arg("-ec").arg(script).current_dir(dir).env("GIT_AUTHOR_NAME", "e").env("GIT_AUTHOR_EMAIL", "e@e").env("GIT_COMMITTER_NAME", "e").env("GIT_COMMITTER_EMAIL", "e@e").env("GIT_CONFIG_GLOBAL", "/dev/null").output().unwrap();
        assert!(out.status.success(), "{script}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    pub struct Lab {
        pub dir: PathBuf,
        pub repo: PathBuf,
    }

    impl Drop for Lab {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    pub fn lab(name: &str) -> Lab {
        let dir = std::env::temp_dir().join(format!("kanna-origin-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir = std::fs::canonicalize(&dir).unwrap();
        sh(&dir, "git init -q -b main repo && cd repo && echo one >one && git add one && git commit -q -m one && git clone -q --bare . ../origin.git && git remote add origin \"$(cd ../origin.git && pwd)\" && git fetch -q origin");
        Lab { repo: dir.join("repo"), dir }
    }

    #[test]
    fn main_is_origin_s_as_last_heard_whatever_the_checkout_has() {
        let lab = lab("heard");
        let first = sh(&lab.repo, "git rev-parse HEAD");
        sh(&lab.repo, "git commit -q --allow-empty -m local && git checkout -q -b elsewhere");
        let main = main_of(&lab.repo).unwrap();
        assert_eq!((main.branch.as_str(), main.head.as_str(), main.merge_name().as_str(), main.from_origin()), ("main", first.as_str(), "origin/main", true));
        sh(&lab.repo, "git push -q origin HEAD:refs/heads/trunk && git fetch -q origin && git remote set-head origin trunk");
        assert_eq!(main_of(&lab.repo).unwrap().refname, "refs/remotes/origin/trunk", "origin's default branch, by any name");
    }

    #[test]
    fn without_an_origin_or_a_main_on_it_main_is_the_checkout_s() {
        let lab = lab("none");
        sh(&lab.repo, "git remote remove origin && git checkout -q -b work && git commit -q --allow-empty -m two");
        let main = main_of(&lab.repo).unwrap();
        assert_eq!((main.branch.as_str(), main.head.as_str(), main.from_origin()), ("work", sh(&lab.repo, "git rev-parse HEAD").as_str(), false));
        sh(&lab.dir, "git init -q --bare empty.git && cd repo && git remote add origin ../empty.git && git fetch -q origin");
        assert_eq!(main_of(&lab.repo).unwrap().refname, "refs/heads/work", "its GitHub repo has no main yet");
        sh(&lab.repo, "git checkout -q --detach");
        assert_eq!(main_of(&lab.repo), None);
    }

    #[test]
    fn a_stand_in_is_main_until_origin_has_it() {
        let lab = lab("stand-in");
        let owed = sh(&lab.repo, "git commit -q --allow-empty -m owed && git update-ref refs/kanna/stand-in HEAD && git reset -q --hard HEAD~1 && git rev-parse refs/kanna/stand-in");
        let main = main_of(&lab.repo).unwrap();
        assert_eq!((main.branch.as_str(), main.head.as_str(), main.merge_name().as_str()), ("main", owed.as_str(), STAND_IN));
        sh(&lab.repo, "git push -q origin refs/kanna/stand-in:refs/heads/main");
        assert_eq!(main_of(&lab.repo).unwrap().merge_name(), "origin/main", "a push by hand settles it too");
    }

    #[test]
    fn a_new_task_starts_from_origin_s_main_and_is_in_main_once_origin_has_it() {
        let lab = lab("tasks");
        sh(&lab.repo, "echo local >local && git add local && git commit -q -m local");
        let Ok(crate::stacks::Made::Worktree { folder, .. }) = crate::stacks::make(&lab.repo, "task-1", vec![]) else { panic!("no worktree") };
        let folder = PathBuf::from(folder);
        assert!(!folder.join("local").exists(), "a commit only on the local main isn't the project's");
        sh(&folder, "echo t >t && git add t && git commit -q -m t");
        sh(&lab.repo, "git merge -q --no-edit task-1");
        assert!(!crate::task_scripts::merged(&lab.repo, &folder), "the local main isn't main");
        sh(&folder, "git push -q origin HEAD:main");
        assert!(crate::task_scripts::merged(&lab.repo, &folder));
        sh(&lab.repo, "git reset -q --hard HEAD~2");
        assert!(matches!(crate::task_scripts::clean_up(&lab.repo, &folder), crate::task_scripts::Cleanup::Removed { .. }), "whatever the checkout has");
    }

    fn tip(repo: &Path, name: &str) -> String {
        sh(repo, &format!("git checkout -q --detach && echo {name} >{name} && git add {name} && git commit -q -m {name} && git rev-parse HEAD && git checkout -q main"))
    }

    fn away_from(repo: &Path) {
        sh(repo, "git config url.http://127.0.0.1:1/.insteadOf \"$(git config remote.origin.url)\"");
    }

    fn back(repo: &Path) {
        sh(repo, "git config --unset url.http://127.0.0.1:1/.insteadOf");
    }

    fn hook(repo: &Path, name: &str, script: &str) {
        sh(repo, &format!("mkdir -p {0} && printf '#!/bin/sh\n{script}\n' >{name} && chmod +x {name}", Path::new(name).parent().unwrap().display()));
    }

    #[test]
    fn a_push_is_taken_once_and_again_when_its_answer_was_lost() {
        let lab = lab("push");
        let remote = Remote::default();
        let a = tip(&lab.repo, "a");
        assert_eq!(remote.push(&lab.repo, &a, "main"), Pushed::Taken);
        assert_eq!(heard(&lab.repo).unwrap().head, a, "and origin's main is known to be there");
        assert_eq!(remote.push(&lab.repo, &a, "main"), Pushed::Taken, "up to date");
        sh(&lab.dir, "git clone -q origin.git other && cd other && git commit -q --allow-empty -m theirs && git push -q origin main");
        assert_eq!(remote.push(&lab.repo, &a, "main"), Pushed::Taken, "origin went on from it");
        assert_eq!(heard(&lab.repo).unwrap().head, sh(&lab.dir, "git -C other rev-parse HEAD"));
    }

    #[test]
    fn a_push_that_lost_the_race_says_main_moved_and_fetches_it() {
        let lab = lab("race");
        let b = tip(&lab.repo, "b");
        let theirs = sh(&lab.dir, "git clone -q origin.git other && cd other && git commit -q --allow-empty -m theirs && git push -q origin main && git rev-parse HEAD");
        assert_eq!(Remote::default().push(&lab.repo, &b, "main"), Pushed::Moved);
        assert_eq!(heard(&lab.repo).unwrap().head, theirs);
        assert_eq!(Remote::default().push(&lab.repo, &b, "main"), Pushed::Moved, "and still does once fetched");
        assert_eq!(sh(&lab.dir, "git -C origin.git rev-parse main"), theirs, "never forced");
    }

    #[test]
    fn a_refusal_says_why_in_origin_s_words_and_no_answer_is_away() {
        let lab = lab("refused");
        let c = tip(&lab.repo, "c");
        hook(&lab.repo, "../origin.git/hooks/pre-receive", "echo main is protected >&2; exit 1");
        assert_eq!(Remote::default().push(&lab.repo, &c, "main"), Pushed::Refused("main is protected".into()));
        away_from(&lab.repo);
        assert!(matches!(Remote::default().push(&lab.repo, &c, "main"), Pushed::Away(why) if why.contains("127.0.0.1")));
        assert!(matches!(Remote::default().fetch(&lab.repo), Fetched::Away(_)));
        back(&lab.repo);
        sh(&lab.dir, "mv origin.git gone.git");
        assert!(matches!(Remote::default().fetch(&lab.repo), Fetched::Refused(why) if why.contains("does not appear to be a git repository")));
    }

    #[test]
    fn a_push_runs_the_repo_s_own_hook_and_an_origin_that_says_nothing_is_away() {
        let lab = lab("hook");
        let d = tip(&lab.repo, "d");
        hook(&lab.repo, ".git/hooks/pre-push", "echo no large files >&2; exit 1");
        assert_eq!(Remote::default().push(&lab.repo, &d, "main"), Pushed::Refused("no large files".into()));
        hook(&lab.repo, ".git/hooks/pre-push", "sleep 30");
        let started = Instant::now();
        let quick = Remote { silent: Some(Duration::from_millis(400)), ..Remote::default() };
        assert!(matches!(quick.push(&lab.repo, &d, "main"), Pushed::Away(_)));
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn a_fetch_finds_origin_s_default_branch_or_that_it_has_none() {
        let lab = lab("default");
        sh(&lab.repo, "git push -q origin HEAD:refs/heads/trunk && git -C ../origin.git symbolic-ref HEAD refs/heads/trunk && git -C ../origin.git branch -q -D main && git update-ref -d refs/remotes/origin/main && git remote set-head origin -d 2>/dev/null || true");
        assert_eq!(heard(&lab.repo), None);
        assert!(matches!(Remote::default().fetch(&lab.repo), Fetched::At(main) if main.branch == "trunk"));
        assert_eq!(main_of(&lab.repo).unwrap().branch, "trunk", "and remembers it");
        sh(&lab.dir, "git init -q --bare empty.git && git -C repo remote remove origin && git -C repo remote add origin \"$PWD/empty.git\"");
        assert_eq!(Remote::default().fetch(&lab.repo), Fetched::NoMain);
    }

    #[test]
    fn git_s_words_lose_their_progress_and_any_secret() {
        assert_eq!(words("Enumerating objects: 3, done.\nremote: \nremote: error: GH006: Protected branch update failed.\nTo github.com:a/b\nerror: failed to push some refs", "x"), "error: GH006: Protected branch update failed.");
        assert_eq!(words("fatal: unable to access https://me:token@example.com/a/", "x"), "fatal: unable to access https://example.com/a/");
        assert_eq!(words("To x\n", "[remote rejected] (no)"), "[remote rejected] (no)");
        for (said, is) in [("fatal: unable to access 'https://github.com/a/b/': Could not resolve host: github.com", true), ("ssh: connect to host github.com port 22: Operation timed out", true), ("fatal: unable to access 'u': The requested URL returned error: 503", true), ("fatal: Authentication failed for 'u'", false), ("fatal: could not read Username for 'https://github.com': terminal prompts disabled", false), ("git@github.com: Permission denied (publickey).", false), ("remote: Repository not found.", false)] {
            assert_eq!(away(said), is, "{said}");
        }
    }

    fn moved(lab: &Lab, script: &str) {
        sh(&lab.dir, &format!("rm -rf other && git clone -q origin.git other && cd other && {script}"));
        assert!(matches!(Remote::default().fetch(&lab.repo), Fetched::At(_)));
    }

    #[test]
    fn what_the_stand_in_owes_says_how_the_two_mains_stand() {
        let lab = lab("owed");
        assert_eq!(survey(&lab.repo), None);
        let a = tip(&lab.repo, "a");
        stand_in_at(&lab.repo, &a).unwrap();
        let stands = || survey(&lab.repo).map(|owed| (owed.landings.len(), owed.standing));
        assert_eq!(stands(), Some((1, Standing::Ahead)));
        moved(&lab, "echo t >t && git add t && git commit -q -m t && git push -q origin main");
        assert!(matches!(stands(), Some((1, Standing::Apart { conflicts, .. })) if conflicts.is_empty()));
        moved(&lab, "echo theirs >a && git add a && git commit -q -m a && git push -q origin main");
        assert!(matches!(stands(), Some((1, Standing::Apart { conflicts, .. })) if conflicts == ["a"]));
        sh(&lab.repo, "git checkout -q --detach refs/kanna/stand-in && git merge -q -X ours -m both origin/main && git push -q origin HEAD:main && git checkout -q main");
        assert_eq!(stands(), Some((0, Standing::Settled)), "origin has the landing");
        assert_eq!((survey(&lab.repo), stand_in(&lab.repo)), (None, None), "so nothing stands in");
    }

    #[test]
    fn a_main_rewritten_while_landings_are_owed_is_told_apart_from_one_that_moved() {
        let lab = lab("rewritten");
        moved(&lab, "git commit -q --allow-empty -m two && git push -q origin main");
        sh(&lab.repo, "git merge -q --ff-only origin/main");
        let a = tip(&lab.repo, "a");
        stand_in_at(&lab.repo, &a).unwrap();
        moved(&lab, "git reset -q --hard HEAD~1 && git push -q -f origin main");
        assert!(matches!(survey(&lab.repo).unwrap().standing, Standing::Rewritten { .. }), "a push would put back what was removed");
        assert!(matches!(survey(&lab.repo).unwrap().standing, Standing::Rewritten { .. }), "and stays so until someone decides");
    }
}
