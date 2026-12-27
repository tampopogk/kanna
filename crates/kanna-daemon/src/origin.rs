use crate::tasks::git;
use std::path::Path;

pub const STAND_IN: &str = "refs/kanna/stand-in";

const REMOTE: &str = "refs/remotes/origin";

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
}
