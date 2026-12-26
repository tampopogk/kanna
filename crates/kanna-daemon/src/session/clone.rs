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

pub fn plain_url(url: &str) -> bool {
    let word = |s: &str, more: &str| !s.is_empty() && !s.starts_with(['-', '.']) && s.chars().all(|c| c.is_ascii_alphanumeric() || more.contains(c));
    let (host, path) = match url.split_once("://") {
        Some((scheme, rest)) => {
            let Some((authority, path)) = rest.split_once('/') else { return false };
            let (user, host) = authority.rsplit_once('@').map_or((None, authority), |(user, host)| (Some(user), host));
            let (host, port) = host.split_once(':').map_or((host, None), |(host, port)| (host, Some(port)));
            let allowed = match scheme {
                "https" => user.is_none(),
                "ssh" => user.is_none_or(|user| word(user, "-_.")),
                _ => false,
            };
            if !allowed || port.is_some_and(|port| port.parse::<u16>().is_err()) {
                return false;
            }
            (host, path)
        }
        None => {
            let Some((authority, path)) = url.split_once(':') else { return false };
            let (user, host) = authority.split_once('@').map_or((None, authority), |(user, host)| (Some(user), host));
            if user.is_some_and(|user| !word(user, "-_.")) {
                return false;
            }
            (host, path)
        }
    };
    word(host, "-.") && path.split('/').all(|part| word(part, "-_.~+"))
}

fn inside_another(repos: &Path, place: &Path) -> Option<PathBuf> {
    place.ancestors().skip(1).take_while(|folder| *folder != repos && folder.starts_with(repos)).find(|folder| fs::symlink_metadata(folder).is_ok_and(|m| !m.is_dir()) || folder.join(".git").symlink_metadata().is_ok()).map(Path::to_path_buf)
}

pub fn place(repos: &Path, url: Option<&str>, name: &str) -> Result<PathBuf, String> {
    if name.is_empty() || name.starts_with('.') || name.contains(['/', '\\']) || name.chars().any(char::is_control) {
        return Err(format!("\"{name}\" isn't a project's name"));
    }
    if let Some(url) = url.filter(|url| !plain_url(url)) {
        return Err(format!("its origin isn't one Kanna clones from: {}", url.escape_default()));
    }
    let place = repos.join(place_of(url, name));
    match inside_another(repos, &place) {
        Some(other) => Err(format!("{} would be inside {}, which isn't a folder of projects", place.display(), other.display())),
        None => Ok(place),
    }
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

pub async fn make(repos: &Path, name: &str, bundle: &Path, main: &Main, url: Option<&str>, project: &str) -> Result<PathBuf, String> {
    let place = &place(repos, url, name)?;
    free(place)?;
    let staged = place.with_file_name(format!(".{}.moving", place.file_name().and_then(|n| n.to_str()).unwrap_or("project")));
    let _ = fs::remove_dir_all(&staged);
    let (into, from, at, origin) = (staged.clone(), bundle.to_path_buf(), main.clone(), url.map(String::from));
    let made = crate::runtime::off_loop(move || fill(&into, &from, &at, origin.as_deref())).await.unwrap_or_else(|| Err("the clone was cut short".into()));
    let ours = match &made {
        Ok(()) => identity_now(&staged).await,
        Err(_) => None,
    };
    let placed = made.and_then(|()| match ours.as_deref() == Some(project) {
        true => {
            let _ = fs::remove_dir(place);
            fs::rename(&staged, place).map(|()| place.clone()).map_err(|e| format!("can't make {}: {e}", place.display()))
        }
        false => Err("what came isn't the project it's named as".into()),
    });
    if placed.is_err() {
        let _ = fs::remove_dir_all(&staged);
    }
    placed
}

pub fn unmake(repo: &Path) {
    let heads = git(repo, &["for-each-ref", "--format=%(refname)", "refs/heads"]).unwrap_or_default();
    let untouched = heads.lines().count() == 1 && git(repo, &["status", "--porcelain", "--ignored"]).is_ok_and(|s| s.is_empty()) && git(repo, &["reflog", "--format=%H"]).is_ok_and(|log| log.lines().count() <= 1);
    match untouched {
        true => {
            let _ = fs::remove_dir_all(repo);
        }
        false => log!("kanna-daemon: keeps the clone {} made for a planner that didn't arrive: something in it changed", repo.display()),
    }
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

    fn make_now(repos: &Path, name: &str, bundle: &Path, main: &Main, url: Option<&str>, project: &str) -> Result<PathBuf, String> {
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(make(repos, name, bundle, main, url, project))
    }

    #[test]
    fn a_project_not_checked_out_there_is_made_at_its_place_with_main_and_its_origin() {
        let dir = lab("made");
        let repo = source(&dir);
        let main = main_of(&repo).unwrap();
        let sent = bundle(&repo, &[], dir.join("b"));
        let url = without_secret("https://me:secret@example.com/team/notes.git");
        assert_eq!(url, "https://example.com/team/notes.git", "a login in the URL stays behind");
        let repos = dir.join("repos");
        let to = make_now(&repos, "notes", &sent, &main, Some(&url), "url:example.com/team/notes").unwrap();
        assert_eq!(to, dir.join("repos/team/notes"));
        assert_eq!((git(&to, &["rev-parse", "main"]).unwrap(), git(&to, &["status", "--porcelain"]).unwrap()), (main.commit.clone(), String::new()));
        assert_eq!(fs::read_to_string(to.join("one")).unwrap(), "one");
        assert_eq!(git(&to, &["remote", "get-url", "origin"]).unwrap(), url);
        assert!(make_now(&repos, "notes", &sent, &main, Some(&url), "url:example.com/team/notes").unwrap_err().contains("there already"));
        assert!(make_now(&repos, "other", &sent, &main, Some("https://example.com/team/other.git"), "url:example.com/team/else").is_err());
        assert!(place(&repos, Some("https://example.com/team/notes/inner.git"), "inner").unwrap_err().contains("would be inside"), "never inside another project");
        std::os::unix::fs::symlink(&dir, repos.join("linked")).unwrap();
        assert!(place(&repos, Some("https://example.com/linked/notes.git"), "notes").unwrap_err().contains("would be inside"), "never through a link");
        assert_eq!(fs::read_dir(dir.join("repos/team")).unwrap().count(), 1, "a refusal leaves nothing");
        assert!(place(&dir, None, "../x").is_err());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn only_a_plain_https_or_ssh_origin_is_written_to_a_clone() {
        for url in ["https://github.com/me/notes.git", "https://example.com:8443/me/notes", "git@github.com:me/notes.git", "ssh://git@example.com:22/me/notes.git", "work:me/notes.git"] {
            assert!(plain_url(url), "{url}");
        }
        for url in ["ext::sh -c x", "https://me:pw@example.com/me/notes", "https://a.com?@b.com/me/notes", "https://a.com#@b.com/me/notes", "http://a.com/me/notes", "file:///x/y", "/x/y", "-oProxyCommand=x:me/notes", "ssh://-oProxyCommand=x/me/notes", "git@a.com:../me", "https://a.com/me/no tes", "https://a.com/me\\notes", "https://a.com/me/notes\n", "https://a.com:x/me/notes", ""] {
            assert!(!plain_url(url), "{url}");
        }
    }

    #[test]
    fn main_is_forwarded_only_when_nothing_there_would_be_lost() {
        let dir = lab("forwarded");
        let repo = source(&dir);
        let old = main_of(&repo).unwrap();
        let to = make_now(&dir.join("repos"), "notes", &bundle(&repo, &[], dir.join("b")), &old, Some("https://example.com/team/notes.git"), "url:example.com/team/notes").unwrap();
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
