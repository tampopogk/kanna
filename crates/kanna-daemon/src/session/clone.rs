use crate::projects::{identity_now, place_of};
use crate::tasks::git;
use std::fs;
use std::path::{Path, PathBuf};

const MAIN: &str = "refs/kanna/moved-main";

#[derive(Clone, Debug, PartialEq)]
pub struct Main {
    pub branch: String,
    pub commit: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Caught {
    Same,
    Forwarded { from: String },
    Left { at: String, why: String },
}

pub fn main_of(repo: &Path) -> Result<Main, String> {
    let named = git(repo, &["symbolic-ref", "--quiet", "--short", "refs/remotes/origin/HEAD"]).ok().and_then(|b| b.strip_prefix("origin/").map(String::from));
    let local = |b: &str| git(repo, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{b}")]).ok();
    let candidates = named.into_iter().chain(["main".to_string(), "master".to_string()]).chain(git(repo, &["symbolic-ref", "--quiet", "--short", "HEAD"]).ok());
    candidates.into_iter().find_map(|branch| local(&branch).map(|commit| Main { branch, commit })).ok_or_else(|| format!("{} has no commits on its main branch", repo.display()))
}

pub fn without_secret(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://").filter(|(scheme, _)| scheme.starts_with("http")) else { return url.to_string() };
    let (host, path) = rest.split_once('/').map_or((rest, None), |(host, path)| (host, Some(path)));
    let host = host.rsplit_once('@').map_or(host, |(_, host)| host);
    format!("{scheme}://{host}{}", path.map_or(String::new(), |path| format!("/{path}")))
}

pub fn place(repos: &Path, url: Option<&str>, name: &str) -> Result<PathBuf, String> {
    if name.is_empty() || name.starts_with('.') || name.contains(['/', '\\']) || name.chars().any(char::is_control) {
        return Err(format!("\"{name}\" isn't a project's name"));
    }
    Ok(repos.join(place_of(url, name)))
}

pub fn free(place: &Path) -> Result<(), String> {
    let empty = match fs::read_dir(place) {
        Ok(mut listed) => listed.next().is_none(),
        Err(_) => fs::symlink_metadata(place).is_err(),
    };
    match empty {
        true => Ok(()),
        false => Err(format!("{} is there already, and isn't a clone of the project", place.display())),
    }
}

fn valid(repo: &Path, main: &Main) -> Result<(), String> {
    let sha = main.commit.len() >= 40 && main.commit.bytes().all(|b| b.is_ascii_hexdigit());
    if !sha || main.branch.starts_with('-') || git(repo, &["check-ref-format", "--branch", &main.branch]).is_err() {
        return Err("the package doesn't say which commit main is at".into());
    }
    Ok(())
}

fn fetch(repo: &Path, bundle: &Path, main: &Main) -> Result<(), String> {
    git(repo, &["fetch", "--no-tags", "--quiet", &bundle.to_string_lossy(), &format!("+refs/heads/{}:{MAIN}", main.branch)])?;
    let came = git(repo, &["rev-parse", "--verify", MAIN]);
    let _ = git(repo, &["update-ref", "-d", MAIN]);
    match came? == main.commit {
        true => Ok(()),
        false => Err(format!("the bundle's {} isn't at {}", main.branch, main.commit)),
    }
}

pub async fn make(place: &Path, bundle: &Path, main: &Main, url: Option<&str>, project: &str) -> Result<(), String> {
    free(place)?;
    let staged = place.with_file_name(format!(".{}.moving", place.file_name().and_then(|n| n.to_str()).unwrap_or("project")));
    let _ = fs::remove_dir_all(&staged);
    let made = fill(&staged, bundle, main, url);
    let ours = match &made {
        Ok(()) => identity_now(&staged).await,
        Err(_) => None,
    };
    let placed = made.and_then(|()| match ours.as_deref() == Some(project) {
        true => {
            let _ = fs::remove_dir(place);
            fs::rename(&staged, place).map_err(|e| format!("can't make {}: {e}", place.display()))
        }
        false => Err("what came isn't the project it's named as".into()),
    });
    if placed.is_err() {
        let _ = fs::remove_dir_all(&staged);
    }
    placed
}

fn fill(staged: &Path, bundle: &Path, main: &Main, url: Option<&str>) -> Result<(), String> {
    fs::create_dir_all(staged).map_err(|e| format!("can't make {}: {e}", staged.display()))?;
    valid(staged, main)?;
    git(staged, &["init", "--quiet", &format!("--initial-branch={}", main.branch)])?;
    if let Some(url) = url {
        git(staged, &["config", "remote.origin.url", url])?;
        git(staged, &["config", "remote.origin.fetch", "+refs/heads/*:refs/remotes/origin/*"])?;
    }
    fetch(staged, bundle, main)?;
    git(staged, &["reset", "--hard", "--quiet", &main.commit]).map(|_| ())
}

pub fn catch_up(repo: &Path, bundle: Option<&Path>, main: &Main) -> Caught {
    let at = git(repo, &["rev-parse", "--verify", &format!("refs/heads/{}", main.branch)]).unwrap_or_default();
    let left = |why: String| Caught::Left { at: at.clone(), why };
    if let Err(why) = valid(repo, main) {
        return left(why);
    }
    if at == main.commit {
        return Caught::Same;
    }
    if let Some(Err(why)) = bundle.map(|bundle| fetch(repo, bundle, main)) {
        return left(why);
    }
    let on = git(repo, &["symbolic-ref", "--quiet", "--short", "HEAD"]).unwrap_or_else(|_| "no branch".into());
    if on != main.branch {
        return left(format!("the main checkout is on {on}"));
    }
    if git(repo, &["merge-base", "--is-ancestor", &main.commit, &at]).is_ok() {
        return left("it's ahead".into());
    }
    if git(repo, &["merge-base", "--is-ancestor", &at, &main.commit]).is_err() {
        return left("the two have diverged".into());
    }
    if !git(repo, &["status", "--porcelain", "--untracked-files=no"]).is_ok_and(|s| s.is_empty()) {
        return left("the main checkout has uncommitted changes".into());
    }
    match git(repo, &["merge", "--ff-only", "--quiet", &main.commit]) {
        Ok(_) => Caught::Forwarded { from: at },
        Err(why) => left(why),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transfer;

    fn lab(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("kanna-clone-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn commit(repo: &Path, file: &str) -> String {
        fs::write(repo.join(file), file).unwrap();
        git(repo, &["add", "-A"]).unwrap();
        git(repo, &["-c", "user.email=e@e", "-c", "user.name=e", "commit", "-qm", file]).unwrap();
        git(repo, &["rev-parse", "HEAD"]).unwrap()
    }

    fn source(dir: &Path) -> PathBuf {
        let repo = dir.join("from/notes");
        fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]).unwrap();
        git(&repo, &["remote", "add", "origin", "https://me:secret@example.com/team/notes.git"]).unwrap();
        commit(&repo, "one");
        repo
    }

    fn bundle(repo: &Path, theirs: &[String], out: PathBuf) -> PathBuf {
        transfer::bundle(repo, "main", theirs, &out).unwrap();
        out
    }

    fn make_now(place: &Path, bundle: &Path, main: &Main, url: Option<&str>, project: &str) -> Result<(), String> {
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(make(place, bundle, main, url, project))
    }

    #[test]
    fn a_project_not_checked_out_there_is_made_at_its_place_with_main_and_its_origin() {
        let dir = lab("made");
        let repo = source(&dir);
        let main = main_of(&repo).unwrap();
        let sent = bundle(&repo, &[], dir.join("b"));
        let url = without_secret("https://me:secret@example.com/team/notes.git");
        assert_eq!(url, "https://example.com/team/notes.git", "a login in the URL stays behind");
        let to = place(&dir.join("repos"), Some(&url), "notes").unwrap();
        assert_eq!(to, dir.join("repos/team/notes"));
        make_now(&to, &sent, &main, Some(&url), "url:example.com/team/notes").unwrap();
        assert_eq!((git(&to, &["rev-parse", "main"]).unwrap(), git(&to, &["status", "--porcelain"]).unwrap()), (main.commit.clone(), String::new()));
        assert_eq!(fs::read_to_string(to.join("one")).unwrap(), "one");
        assert_eq!(git(&to, &["remote", "get-url", "origin"]).unwrap(), url);
        assert!(make_now(&to, &sent, &main, Some(&url), "url:example.com/team/notes").unwrap_err().contains("there already"));
        let other = dir.join("repos/team/other");
        assert!(make_now(&other, &sent, &main, Some(&url), "url:example.com/team/else").is_err());
        assert_eq!(fs::read_dir(dir.join("repos/team")).unwrap().count(), 1, "a refusal leaves nothing");
        assert!(place(&dir, None, "../x").is_err());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn main_is_forwarded_only_when_nothing_there_would_be_lost() {
        let dir = lab("forwarded");
        let repo = source(&dir);
        let old = main_of(&repo).unwrap();
        let to = dir.join("repos/team/notes");
        make_now(&to, &bundle(&repo, &[], dir.join("b")), &old, Some("https://example.com/team/notes.git"), "url:example.com/team/notes").unwrap();
        assert_eq!(catch_up(&to, None, &old), Caught::Same);
        commit(&repo, "two");
        let new = main_of(&repo).unwrap();
        let sent = bundle(&repo, &transfer::heads(&to), dir.join("b2"));
        let left = |caught: Caught| match caught {
            Caught::Left { why, .. } => why,
            other => panic!("{other:?}"),
        };
        fs::write(to.join("one"), "mine").unwrap();
        assert!(left(catch_up(&to, Some(&sent), &new)).contains("uncommitted"));
        git(&to, &["checkout", "-q", "one"]).unwrap();
        git(&to, &["checkout", "-qb", "mine"]).unwrap();
        assert!(left(catch_up(&to, Some(&sent), &new)).contains("on mine"));
        git(&to, &["checkout", "-q", "main"]).unwrap();
        assert_eq!(catch_up(&to, Some(&sent), &new), Caught::Forwarded { from: old.commit.clone() });
        assert_eq!(fs::read_to_string(to.join("two")).unwrap(), "two");
        assert!(left(catch_up(&to, None, &old)).contains("ahead"));
        commit(&repo, "three");
        commit(&to, "theirs");
        let three = main_of(&repo).unwrap();
        assert!(left(catch_up(&to, Some(&bundle(&repo, &[], dir.join("b3"))), &three)).contains("diverged"));
        fs::remove_dir_all(&dir).unwrap();
    }
}
