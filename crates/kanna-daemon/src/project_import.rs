use crate::projects::{canonical, home_place, identity_off_loop, tilde};
use kanna_mux::json::{json, Value};
use kanna_mux::{project, KmuxError};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

#[derive(Clone, Debug, PartialEq)]
pub struct Import {
    pub from: PathBuf,
    pub to: PathBuf,
}

impl Import {
    pub fn froms(&self) -> Vec<PathBuf> {
        let mut froms = vec![self.from.clone()];
        if let Ok(rest) = self.from.strip_prefix("/private") {
            froms.push(Path::new("/").join(rest));
        }
        froms
    }

    pub fn shifted(&self, text: &str) -> Option<String> {
        self.froms().iter().find_map(|from| shifted(text, from, &self.to))
    }

    pub fn holds(&self, text: &str) -> bool {
        self.shifted(text).is_some()
    }

    fn shift(&self, path: &Path) -> Option<PathBuf> {
        let found = self.froms().iter().find_map(|from| shift(path, from, &self.to));
        found.or_else(|| path.canonicalize().ok().and_then(|real| shift(&real, &self.from, &self.to)))
    }
}

fn refused(code: &str, message: String) -> KmuxError {
    KmuxError::new(code, message)
}

pub fn expand(path: &str, home: &Path) -> PathBuf {
    match path {
        "~" => home.to_path_buf(),
        _ => path.strip_prefix("~/").map_or_else(|| PathBuf::from(path), |rest| home.join(rest)),
    }
}

pub fn plan(repos: &Path, path: &Path, homes: &[PathBuf]) -> Result<Import, KmuxError> {
    if !path.is_dir() {
        return Err(refused("not_found", format!("no folder {}", path.display())));
    }
    let from = project(path.to_str()).ok_or_else(|| refused("not_found", format!("no folder {}", path.display())))?;
    if !canonical(path).starts_with(&from) && common_dir(path) != Some(from.join(".git")) {
        return Err(refused("bad_request", format!("{} names {} as its repo, which git doesn't agree with: give the repo's own folder", tilde(&canonical(path)), tilde(&from))));
    }
    let repos = canonical(repos);
    if from.parent().is_none() || homes.iter().any(|home| canonical(home) == from) || repos.starts_with(&from) {
        return Err(refused("bad_request", format!("{} isn't a project: give a project's folder", tilde(&from))));
    }
    let to = repos.join(home_place(&from));
    if to == from {
        return Err(refused("in_place", format!("{} is in its place already", tilde(&from))));
    }
    if to.exists() || fs::symlink_metadata(&to).is_ok() {
        let theirs = identity_off_loop(&canonical(&to));
        return Err(match identity_off_loop(&from).filter(|mine| mine.starts_with("url:") && Some(mine) == theirs.as_ref()) {
            Some(same) => refused(
                "clash",
                format!("{} and {} are both clones of {}, and a project has one place: keep one of them (remove the other, or give it another origin), then import again", tilde(&from), tilde(&to), &same[4..]),
            ),
            None => refused("taken", format!("{} is already there, and isn't {}: move it away first", tilde(&to), tilde(&from))),
        });
    }
    Ok(Import { from, to })
}

fn common_dir(path: &Path) -> Option<PathBuf> {
    let out = Command::new("git").arg("-C").arg(path).args(["rev-parse", "--path-format=absolute", "--git-common-dir"]).output().ok().filter(|o| o.status.success())?;
    Some(canonical(Path::new(String::from_utf8_lossy(&out.stdout).trim())))
}

pub fn shift(path: &Path, from: &Path, to: &Path) -> Option<PathBuf> {
    let rest = path.strip_prefix(from).ok()?;
    Some(if rest.as_os_str().is_empty() { to.to_path_buf() } else { to.join(rest) })
}

pub fn shifted(text: &str, from: &Path, to: &Path) -> Option<String> {
    shift(Path::new(text), from, to).map(|p| p.to_string_lossy().into_owned())
}

#[derive(Debug, Default, PartialEq)]
pub struct Copied {
    pub worktrees: usize,
    pub outside: Vec<PathBuf>,
}

pub struct Moved {
    pub copied: Copied,
    pub sessions: Carried,
    pub mentions: Vec<String>,
}

pub fn moved(plan: &Import) -> Result<Moved, String> {
    let copied = copy(plan)?;
    let mut sessions = Carried::default();
    for from in plan.froms() {
        let found = Stores::here().carry(&from, &plan.to);
        sessions = Carried { claude: sessions.claude + found.claude, codex: sessions.codex + found.codex, opencode: sessions.opencode + found.opencode, trusted: sessions.trusted || found.trusted, kept: [sessions.kept, found.kept].concat() };
    }
    Ok(Moved { copied, sessions, mentions: mentions(&crate::agents::home(), &plan.to, &plan.from) })
}

pub fn copy(plan: &Import) -> Result<Copied, String> {
    let parent = plan.to.parent().ok_or_else(|| format!("{} has no folder to go in", tilde(&plan.to)))?;
    fs::create_dir_all(parent).map_err(|e| format!("couldn't make {}: {e}", tilde(parent)))?;
    let name = plan.to.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let staging = parent.join(format!(".{name}.importing"));
    let _ = fs::remove_dir_all(&staging);
    if let Err(error) = clone_tree(&plan.from, &staging) {
        let _ = fs::remove_dir_all(&staging);
        return Err(format!("couldn't copy {} to {}: {error}", tilde(&plan.from), tilde(&plan.to)));
    }
    if let Err(error) = fs::rename(&staging, &plan.to) {
        let _ = fs::remove_dir_all(&staging);
        return Err(format!("couldn't put the copy at {}: {error}", tilde(&plan.to)));
    }
    rejoin(plan).inspect_err(|_| {
        let _ = fs::remove_dir_all(&plan.to);
    })
}

pub fn clone_tree(from: &Path, to: &Path) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::ffi::OsStrExt;
        let src = std::ffi::CString::new(from.as_os_str().as_bytes()).map_err(|e| e.to_string())?;
        let dst = std::ffi::CString::new(to.as_os_str().as_bytes()).map_err(|e| e.to_string())?;
        if unsafe { libc::clonefile(src.as_ptr(), dst.as_ptr(), 0) } == 0 {
            return Ok(());
        }
        let _ = fs::remove_dir_all(to);
    }
    let how: &[&str] = if cfg!(target_os = "macos") { &["-Rp"] } else { &["-a", "--reflink=auto"] };
    let out = Command::new("cp").args(how).arg(from).arg(to).output().map_err(|e| format!("couldn't run cp: {e}"))?;
    match out.status.success() {
        true => Ok(()),
        false => Err(String::from_utf8_lossy(&out.stderr).trim().to_string()),
    }
}

fn lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other),
        }
    }
    out
}

fn rejoin(plan: &Import) -> Result<Copied, String> {
    let mut copied = Copied::default();
    let Ok(listed) = fs::read_dir(plan.to.join(".git/worktrees")) else { return Ok(copied) };
    let mut repair = vec![];
    for entry in listed.flatten() {
        let Ok(text) = fs::read_to_string(entry.path().join("gitdir")) else { continue };
        let dotgit = lexical(&plan.from.join(".git/worktrees").join(entry.file_name()).join(text.trim()));
        let Some(tree) = dotgit.parent().map(Path::to_path_buf) else { continue };
        match plan.shift(&tree) {
            Some(moved) if moved.is_dir() => {
                let file = moved.join(".git");
                if let Some(pointed) = fs::read_to_string(&file).ok().and_then(|t| t.strip_prefix("gitdir: ").map(|p| p.trim().to_string())) {
                    if let Some(admin) = plan.shift(Path::new(&pointed)) {
                        fs::write(&file, format!("gitdir: {}\n", admin.display())).map_err(|e| format!("couldn't write {}: {e}", tilde(&file)))?;
                    }
                }
                repair.push(moved);
            }
            Some(_) => {}
            None => {
                fs::remove_dir_all(entry.path()).map_err(|e| format!("couldn't leave {} out of the copy: {e}", tilde(&tree)))?;
                if tree.is_dir() {
                    copied.outside.push(tree);
                }
            }
        }
    }
    copied.outside.sort();
    if repair.is_empty() {
        return Ok(copied);
    }
    let out = Command::new("git").arg("-C").arg(&plan.to).args(["worktree", "repair"]).args(&repair).output().map_err(|e| format!("couldn't run git worktree repair: {e}"))?;
    if !out.status.success() {
        return Err(format!("git worktree repair failed in {}: {}", tilde(&plan.to), String::from_utf8_lossy(&out.stderr).trim()));
    }
    copied.worktrees = repair.len();
    Ok(copied)
}

#[derive(Clone, Debug)]
pub struct Stores {
    pub claude: PathBuf,
    pub claude_config: PathBuf,
    pub codex: PathBuf,
    pub opencode: PathBuf,
}

#[derive(Debug, Default, PartialEq)]
pub struct Carried {
    pub claude: usize,
    pub codex: usize,
    pub opencode: usize,
    pub trusted: bool,
    pub kept: Vec<String>,
}

impl Carried {
    pub fn to_value(&self) -> Value {
        json!({ "claude": self.claude, "codex": self.codex, "opencode": self.opencode, "trusted": self.trusted, "kept": self.kept })
    }
}

fn trusted(projects: &serde_json::Map<String, Value>, path: &Path) -> bool {
    path.ancestors().any(|folder| projects.get(&*folder.to_string_lossy()).and_then(|p| p.get("hasTrustDialogAccepted")) == Some(&Value::Bool(true)))
}

impl Stores {
    pub fn here() -> Stores {
        let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
        let home = crate::agents::home();
        let ours = var("KANNA_AGENTS_HOME").is_some();
        let dir = |name: &str, default: &str| var(name).filter(|_| !ours).unwrap_or_else(|| home.join(default));
        let claude_config = var("CLAUDE_CONFIG_DIR").filter(|_| !ours).map_or_else(|| home.join(".claude.json"), |dir| dir.join(".claude.json"));
        Stores { claude: dir("CLAUDE_CONFIG_DIR", ".claude"), claude_config, codex: dir("CODEX_HOME", ".codex"), opencode: dir("XDG_DATA_HOME", ".local/share").join("opencode") }
    }

    pub fn carry(&self, from: &Path, to: &Path) -> Carried {
        let mut carried = Carried::default();
        self.claude_folders(from, to, &mut carried);
        carried.trusted = self.claude_projects(from, to).unwrap_or_else(|error| {
            carried.kept.push(format!("Claude's folder settings in {}: {error}", tilde(&self.claude_config)));
            false
        });
        carried.codex = self.codex_rollouts(from, to);
        carried.opencode = self.opencode_sessions(from, to).unwrap_or_else(|error| {
            carried.kept.push(format!("opencode's sessions in {}: {error}", tilde(&self.opencode)));
            0
        });
        carried
    }

    fn claude_folders(&self, from: &Path, to: &Path, carried: &mut Carried) {
        let projects = self.claude.join("projects");
        let (old, new) = (claude_name(from), claude_name(to));
        let Ok(listed) = fs::read_dir(&projects) else { return };
        let names: Vec<String> = listed.flatten().filter(|e| e.path().is_dir()).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        for name in names {
            let ours = name == old || name.strip_prefix(&old).and_then(|rest| rest.strip_prefix('-')).is_some_and(|rest| rest.starts_with("-kanna-worktrees-") || descendant(to, rest));
            if !ours {
                continue;
            }
            let target = projects.join(format!("{new}{}", &name[old.len()..]));
            copy_into(&projects.join(&name), &target, &mut carried.kept);
            carried.claude += 1;
        }
    }

    fn claude_projects(&self, from: &Path, to: &Path) -> Result<bool, String> {
        let text = match fs::read_to_string(&self.claude_config) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(error.to_string()),
        };
        let mut config: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        let Some(projects) = config.get_mut("projects").and_then(Value::as_object_mut) else { return Ok(false) };
        let was = trusted(projects, from);
        let mut changed = false;
        let carried: Vec<(String, Value)> = projects.iter().filter_map(|(key, entry)| shifted(key, from, to).filter(|new| !projects.contains_key(new)).map(|new| (new, entry.clone()))).collect();
        for (key, entry) in carried {
            projects.insert(key, entry);
            changed = true;
        }
        if was && !trusted(projects, to) {
            let entry = projects.entry(to.to_string_lossy().into_owned()).or_insert_with(|| json!({}));
            if let Some(entry) = entry.as_object_mut() {
                entry.insert("hasTrustDialogAccepted".into(), Value::Bool(true));
                changed = true;
            }
        }
        if changed {
            self.write_claude_config(&config)?;
        }
        Ok(was)
    }

    pub fn trusts(&self, folder: &Path) -> bool {
        let config = fs::read_to_string(&self.claude_config).ok().and_then(|text| serde_json::from_str::<Value>(&text).ok()).unwrap_or(Value::Null);
        config["projects"].as_object().is_some_and(|projects| trusted(projects, folder))
    }

    pub fn trust(&self, folder: &Path) -> Result<(), String> {
        let mut config = match fs::read_to_string(&self.claude_config) {
            Ok(text) => serde_json::from_str::<Value>(&text).map_err(|e| e.to_string())?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => json!({}),
            Err(error) => return Err(error.to_string()),
        };
        if config["projects"].as_object().is_some_and(|projects| trusted(projects, folder)) {
            return Ok(());
        }
        config["projects"][&*folder.to_string_lossy()]["hasTrustDialogAccepted"] = json!(true);
        self.write_claude_config(&config)
    }

    fn write_claude_config(&self, config: &Value) -> Result<(), String> {
        let file = self.claude_config.canonicalize().unwrap_or_else(|_| self.claude_config.clone());
        let staged = file.with_extension("json.kanna-import");
        let out = serde_json::to_string_pretty(config).map_err(|e| e.to_string())?;
        let mode = fs::metadata(&file).map_or(0o600, |meta| std::os::unix::fs::PermissionsExt::mode(&meta.permissions()) & 0o777);
        let _ = fs::remove_file(&staged);
        let written = std::os::unix::fs::OpenOptionsExt::mode(fs::OpenOptions::new().write(true).create_new(true), mode).open(&staged).and_then(|mut f| std::io::Write::write_all(&mut f, out.as_bytes()));
        written.and_then(|()| fs::rename(&staged, &file)).map_err(|e| {
            let _ = fs::remove_file(&staged);
            e.to_string()
        })
    }

    fn codex_rollouts(&self, from: &Path, to: &Path) -> usize {
        let mut count = 0;
        for root in [self.codex.join("sessions"), self.codex.join("archived_sessions")] {
            for rollout in files_under(&root, 4).into_iter().filter(|f| f.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("rollout-") && n.ends_with(".jsonl"))) {
                let Some(first) = first_line(&rollout) else { continue };
                let Ok(meta) = serde_json::from_str::<Value>(&first) else { continue };
                let cwd = meta.get("payload").and_then(|p| p.get("cwd")).and_then(Value::as_str);
                if !cwd.is_some_and(|cwd| shift(Path::new(cwd), from, to).is_some()) {
                    continue;
                }
                if rewrite(&rollout, |text| json_paths(text, "cwd", from, to)) {
                    count += 1;
                }
            }
        }
        count
    }

    fn opencode_sessions(&self, from: &Path, to: &Path) -> Result<usize, String> {
        let file = self.opencode.join("opencode.db");
        if !file.is_file() {
            return Ok(0);
        }
        let db = rusqlite::Connection::open(&file).map_err(|e| e.to_string())?;
        db.busy_timeout(std::time::Duration::from_secs(5)).map_err(|e| e.to_string())?;
        let (old, new) = (from.to_string_lossy(), to.to_string_lossy());
        let mut count = 0;
        for (table, column) in [("session", "directory"), ("project", "worktree")] {
            let has = db.prepare(&format!("select 1 from pragma_table_info('{table}') where name = '{column}'")).and_then(|mut s| s.exists([])).map_err(|e| e.to_string())?;
            if !has {
                continue;
            }
            let sql = format!("update {table} set {column} = ?2 || substr({column}, length(?1) + 1) where {column} = ?1 or substr({column}, 1, length(?1) + 1) = ?1 || '/'");
            let changed = db.execute(&sql, [old.as_ref(), new.as_ref()]).map_err(|e| e.to_string())?;
            if table == "session" {
                count = changed;
            }
        }
        Ok(count)
    }
}

pub fn claude_name(path: &Path) -> String {
    path.to_string_lossy().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect()
}

fn descendant(dir: &Path, rest: &str) -> bool {
    let Ok(listed) = fs::read_dir(dir) else { return false };
    listed.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).any(|child| {
        let name = claude_name(Path::new(&child.file_name()));
        name == rest || rest.strip_prefix(&name).and_then(|r| r.strip_prefix('-')).is_some_and(|r| descendant(&child.path(), r))
    })
}

fn copy_into(from: &Path, to: &Path, kept: &mut Vec<String>) {
    if fs::symlink_metadata(to).is_err() {
        if let Err(error) = clone_tree(from, to) {
            kept.push(format!("{}: {error}", tilde(from)));
        }
        return;
    }
    if !(from.is_dir() && to.is_dir()) {
        kept.push(format!("{} (there's a {} already)", tilde(from), tilde(to)));
        return;
    }
    for entry in fs::read_dir(from).into_iter().flatten().flatten() {
        copy_into(&entry.path(), &to.join(entry.file_name()), kept);
    }
}

fn files_under(root: &Path, depth: usize) -> Vec<PathBuf> {
    let Ok(listed) = fs::read_dir(root) else { return vec![] };
    let mut found = vec![];
    for entry in listed.flatten() {
        match entry.file_type() {
            Ok(kind) if kind.is_dir() && depth > 0 => found.extend(files_under(&entry.path(), depth - 1)),
            Ok(kind) if kind.is_file() => found.push(entry.path()),
            _ => {}
        }
    }
    found
}

fn first_line(file: &Path) -> Option<String> {
    use std::io::{BufRead, Read};
    let mut line = String::new();
    std::io::BufReader::new(fs::File::open(file).ok()?.take(4 << 20)).read_line(&mut line).ok()?;
    Some(line)
}

fn rewrite(file: &Path, change: impl Fn(&str) -> Option<String>) -> bool {
    let Ok(text) = fs::read_to_string(file) else { return false };
    let Some(changed) = change(&text) else { return false };
    let modified = fs::metadata(file).and_then(|m| m.modified()).ok();
    let Ok(mut out) = fs::OpenOptions::new().write(true).truncate(true).open(file) else { return false };
    if std::io::Write::write_all(&mut out, changed.as_bytes()).is_err() {
        return false;
    }
    if let Some(at) = modified {
        let _ = out.set_modified(at);
    }
    true
}

pub fn json_paths(text: &str, key: &str, from: &Path, to: &Path) -> Option<String> {
    let (old, new) = (from.to_string_lossy(), to.to_string_lossy());
    let mut text = text.to_string();
    let mut changed = false;
    for opening in [format!("\"{key}\":\""), format!("\"{key}\": \"")] {
        let mut out = String::with_capacity(text.len());
        let mut rest = text.as_str();
        while let Some(at) = rest.find(&opening) {
            let start = at + opening.len();
            out.push_str(&rest[..start]);
            rest = &rest[start..];
            if rest.starts_with(old.as_ref()) && matches!(rest[old.len()..].chars().next(), Some('"' | '/')) {
                out.push_str(&new);
                rest = &rest[old.len()..];
                changed = true;
            }
        }
        out.push_str(rest);
        text = out;
    }
    changed.then_some(text)
}

const SKIPPED: &[&str] = &["projects", "todos", "shell-snapshots", "statsig", "debug", "logs", "file-history", "session-env", "plugins", "ide", "cache", "paste-cache", "backups", "telemetry", "sessions", "local", "jobs", "shares", "access-audit", "history.jsonl"];

const SHELLS: &[&str] = &[".zshrc", ".zprofile", ".zshenv", ".zlogin", ".bashrc", ".bash_profile", ".profile", ".config/fish/config.fish", ".codex/config.toml", ".codex/AGENTS.md"];

const MENTIONS: usize = 100;

fn small_files(root: &Path, depth: usize, skip: &[&str]) -> Vec<PathBuf> {
    let Ok(listed) = fs::read_dir(root) else { return vec![] };
    let mut found = vec![];
    for entry in listed.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if skip.contains(&name.as_str()) || name.ends_with(".jsonl") {
            continue;
        }
        match entry.file_type() {
            Ok(kind) if kind.is_dir() && depth > 0 => found.extend(small_files(&entry.path(), depth - 1, skip)),
            Ok(kind) if kind.is_file() && entry.metadata().is_ok_and(|m| m.len() <= 256 << 10) => found.push(entry.path()),
            _ => {}
        }
    }
    found
}

pub fn mentions(home: &Path, repo: &Path, from: &Path) -> Vec<String> {
    let mut words = vec![from.to_string_lossy().into_owned()];
    if let Ok(inside) = from.strip_prefix(canonical(home)).or_else(|_| from.strip_prefix(home)) {
        words.push(format!("~/{}", inside.display()));
        words.push(format!("$HOME/{}", inside.display()));
    }
    let mut files = small_files(&home.join(".claude"), 3, SKIPPED);
    files.extend(small_files(&home.join(".agents"), 6, &[]));
    files.extend(SHELLS.iter().map(|f| home.join(f)).filter(|f| fs::metadata(f).is_ok_and(|m| m.is_file() && m.len() <= 16 << 20)));
    let mut found = vec![];
    for file in files {
        let Ok(text) = fs::read_to_string(&file) else { continue };
        for (n, line) in text.lines().enumerate() {
            if words.iter().any(|w| line.contains(w.as_str())) {
                found.push(format!("{}:{}", tilde(&file), n + 1));
            }
        }
    }
    let mut grep = Command::new("git");
    grep.arg("-C").arg(repo).args(["grep", "-n", "-I", "--untracked", "-F"]);
    for word in &words {
        grep.arg("-e").arg(word);
    }
    if let Ok(out) = grep.output() {
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            let mut parts = line.splitn(3, ':');
            if let (Some(file), Some(n)) = (parts.next(), parts.next()) {
                found.push(format!("{}:{n}", tilde(&repo.join(file))));
            }
        }
    }
    found.truncate(MENTIONS);
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;
    use crate::projects::REPOS;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("kanna-import-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir.canonicalize().unwrap()
    }

    fn git(dir: &Path, args: &[&str]) {
        assert!(Command::new("git").args(["-c", "user.email=e@e", "-c", "user.name=e"]).args(args).current_dir(dir).status().unwrap().success(), "git {args:?}");
    }

    fn repo(at: &Path, origin: Option<&str>) {
        fs::create_dir_all(at).unwrap();
        git(at, &["init", "-q", "-b", "main"]);
        git(at, &["commit", "-q", "--allow-empty", "-m", "first"]);
        if let Some(url) = origin {
            git(at, &["remote", "add", "origin", url]);
        }
    }

    #[test]
    fn a_project_is_imported_to_its_place_unless_another_clone_has_it() {
        let dir = folder("plan");
        let repos = dir.join("home").join(REPOS);
        let app = dir.join("work/app");
        repo(&app, Some("git@github.com:someone/app.git"));
        let homes = [dir.join("home")];
        assert_eq!(plan(&repos, &app.join("src").parent().unwrap().join("."), &homes).unwrap(), Import { from: app.clone(), to: repos.join("someone/app") });
        git(&app, &["worktree", "add", "-q", "-b", "task-1", ".kanna-worktrees/task-1"]);
        assert_eq!(plan(&repos, &app.join(".kanna-worktrees/task-1"), &homes).unwrap().from, app, "a worktree imports its repo");
        assert_eq!(plan(&repos, &dir.join("nowhere"), &homes).unwrap_err().code, "not_found");
        let forged = dir.join("forged");
        fs::create_dir_all(&forged).unwrap();
        fs::write(forged.join(".git"), format!("gitdir: {}/.git/worktrees/task-1\n", dir.join("victim").display())).unwrap();
        fs::create_dir_all(dir.join("victim/.git/worktrees/task-1")).unwrap();
        assert_eq!(plan(&repos, &forged, &homes).unwrap_err().code, "bad_request", "a .git file naming another folder doesn't import that folder");
        fs::create_dir_all(dir.join("home")).unwrap();
        assert_eq!(plan(&repos, &dir.join("home"), &homes).unwrap_err().code, "bad_request", "home isn't a project");
        let other = dir.join("elsewhere/app");
        repo(&other, Some("https://github.com/someone/app"));
        fs::create_dir_all(repos.join("someone")).unwrap();
        fs::rename(&other, repos.join("someone/app")).unwrap();
        let clash = plan(&repos, &app, &homes).unwrap_err();
        assert_eq!(clash.code, "clash");
        assert!(clash.message.contains(&app.display().to_string()) && clash.message.contains("repos/someone/app") && clash.message.contains("github.com/someone/app"), "{}", clash.message);
        assert_eq!(plan(&repos, &repos.join("someone/app"), &homes).unwrap_err().code, "in_place");
        fs::remove_dir_all(repos.join("someone/app")).unwrap();
        fs::create_dir_all(repos.join("someone/app")).unwrap();
        assert_eq!(plan(&repos, &app, &homes).unwrap_err().code, "taken", "a folder that isn't a clone of it");
        let local = dir.join("work/notes");
        fs::create_dir_all(&local).unwrap();
        assert_eq!(plan(&repos, &local, &homes).unwrap().to, repos.join("local/notes"), "a folder with no remote goes in local");
        fs::remove_dir_all(&dir).unwrap();
    }

    fn snapshot(at: &Path) -> String {
        let out = Command::new("sh").arg("-c").arg("find . -print0 | sort -z | xargs -0 stat -f '%N %p %z %m' && find . -type f -print0 | sort -z | xargs -0 shasum").current_dir(at).output().unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    fn said(at: &Path, args: &[&str]) -> String {
        String::from_utf8_lossy(&Command::new("git").arg("-C").arg(at).args(args).output().unwrap().stdout).trim().to_string()
    }

    #[test]
    fn the_copy_has_everything_and_the_original_is_left_as_it_was() {
        let dir = folder("copy");
        let app = dir.join("work/app");
        repo(&app, None);
        fs::write(app.join("kept.txt"), "one\n").unwrap();
        git(&app, &["add", "kept.txt"]);
        git(&app, &["commit", "-q", "-m", "kept"]);
        fs::write(app.join("kept.txt"), "stashed\n").unwrap();
        git(&app, &["stash", "-q"]);
        git(&app, &["branch", "side-branch"]);
        fs::write(app.join("kept.txt"), "uncommitted\n").unwrap();
        fs::write(app.join("new.txt"), "untracked\n").unwrap();
        std::os::unix::fs::symlink("kept.txt", app.join("link")).unwrap();
        git(&app, &["worktree", "add", "-q", "-b", "task-1", ".kanna-worktrees/task-1"]);
        fs::write(app.join(".kanna-worktrees/task-1/wip.txt"), "task work\n").unwrap();
        let side = dir.join("side");
        git(&app, &["worktree", "add", "-q", "-b", "elsewhere", side.to_str().unwrap()]);
        let before = (snapshot(&app), snapshot(&side));
        let to = dir.join("repos/local/app");
        let copied = copy(&Import { from: app.clone(), to: to.clone() }).unwrap();
        assert_eq!(copied, Copied { worktrees: 1, outside: vec![side.clone()] });
        assert_eq!((snapshot(&app), snapshot(&side)), before, "the original and its worktrees are as they were, byte for byte");
        assert_eq!(said(&to, &["status", "--porcelain"]), said(&app, &["status", "--porcelain"]));
        assert_eq!(fs::read_to_string(to.join("kept.txt")).unwrap(), "uncommitted\n");
        assert_eq!(fs::read_to_string(to.join("new.txt")).unwrap(), "untracked\n");
        assert_eq!(fs::read_link(to.join("link")).unwrap(), Path::new("kept.txt"), "a link stays a link");
        assert_eq!(said(&to, &["rev-parse", "HEAD", "stash@{0}", "side-branch"]), said(&app, &["rev-parse", "HEAD", "stash@{0}", "side-branch"]), "HEAD, the stash and local branches");
        let tree = to.join(".kanna-worktrees/task-1");
        assert_eq!(fs::read_to_string(tree.join("wip.txt")).unwrap(), "task work\n");
        assert_eq!(said(&tree, &["rev-parse", "--path-format=absolute", "--git-common-dir"]), to.join(".git").display().to_string(), "the copied worktree belongs to the copy");
        assert_eq!(said(&tree, &["status", "--porcelain"]), "?? wip.txt");
        let listed = said(&to, &["worktree", "list", "--porcelain"]);
        assert!(listed.contains(&format!("worktree {}", tree.display())) && !listed.contains(&side.display().to_string()) && !listed.contains("prunable"), "a worktree outside stays with the original: {listed}");
        let original = said(&app, &["worktree", "list", "--porcelain"]);
        assert!(original.contains(&format!("worktree {}", app.join(".kanna-worktrees/task-1").display())) && original.contains(&format!("worktree {}", side.display())), "{original}");
        assert_eq!(said(&side, &["rev-parse", "--path-format=absolute", "--git-common-dir"]), app.join(".git").display().to_string());
        assert!(!dir.join("repos/local/.app.importing").exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_copy_that_fails_leaves_nothing_at_the_place() {
        let dir = folder("fail");
        let app = dir.join("work/app");
        repo(&app, None);
        let blocked = dir.join("repos/local");
        fs::create_dir_all(&blocked).unwrap();
        fs::set_permissions(&blocked, std::os::unix::fs::PermissionsExt::from_mode(0o555)).unwrap();
        let to = blocked.join("app");
        assert!(copy(&Import { from: app.clone(), to: to.clone() }).is_err());
        assert!(fs::symlink_metadata(&to).is_err() && fs::read_dir(&blocked).unwrap().next().is_none());
        fs::set_permissions(&blocked, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn each_agent_finds_its_conversations_in_the_copy() {
        let dir = folder("sessions");
        let (from, to) = (dir.join("work/app"), dir.join("repos/a/app"));
        fs::create_dir_all(to.join(".kanna-worktrees/task-1")).unwrap();
        fs::create_dir_all(to.join("docs/specs")).unwrap();
        let stores = Stores { claude: dir.join(".claude"), claude_config: dir.join(".claude.json"), codex: dir.join(".codex"), opencode: dir.join("opencode") };
        let projects = stores.claude.join("projects");
        let old = claude_name(&from);
        for name in [old.clone(), format!("{old}--kanna-worktrees-task-1"), format!("{old}--kanna-worktrees-task-gone"), format!("{old}-docs-specs"), format!("{old}-old")] {
            fs::create_dir_all(projects.join(&name).join("memory")).unwrap();
            fs::write(projects.join(&name).join("s.jsonl"), "{}\n").unwrap();
        }
        fs::create_dir_all(projects.join(claude_name(&to)).join("memory")).unwrap();
        fs::write(projects.join(claude_name(&to)).join("memory/MEMORY.md"), "kept\n").unwrap();
        fs::write(projects.join(&old).join("memory/MEMORY.md"), "old\n").unwrap();
        fs::write(projects.join(&old).join("memory/notes.md"), "notes\n").unwrap();
        let day = stores.codex.join("sessions/2026/10/29");
        fs::create_dir_all(&day).unwrap();
        let ours = format!("{{\"type\":\"session_meta\",\"payload\":{{\"id\":\"s1\",\"cwd\":\"{}/.kanna-worktrees/task-1\"}}}}\n{{\"type\":\"turn_context\",\"payload\":{{\"cwd\":\"{}\"}}}}\n", from.display(), from.display());
        let theirs = format!("{{\"type\":\"session_meta\",\"payload\":{{\"id\":\"s2\",\"cwd\":\"{}-old\"}}}}\n", from.display());
        fs::write(day.join("rollout-1.jsonl"), &ours).unwrap();
        fs::write(day.join("rollout-2.jsonl"), &theirs).unwrap();
        let before = fs::metadata(day.join("rollout-1.jsonl")).unwrap().modified().unwrap();
        fs::create_dir_all(&stores.opencode).unwrap();
        let db = rusqlite::Connection::open(stores.opencode.join("opencode.db")).unwrap();
        db.execute_batch(&format!("create table session (id text, directory text); insert into session values ('o1', '{}'), ('o2', '{}-old'), ('o3', '{}/sub');", from.display(), from.display(), from.display())).unwrap();
        drop(db);
        let carried = stores.carry(&from, &to);
        assert_eq!((carried.claude, carried.codex, carried.opencode), (4, 1, 2), "{carried:?}");
        let mut names: Vec<String> = fs::read_dir(&projects).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        let new = claude_name(&to);
        let mut wanted = vec![new.clone(), format!("{new}--kanna-worktrees-task-1"), format!("{new}--kanna-worktrees-task-gone"), format!("{new}-docs-specs"), old.clone(), format!("{old}--kanna-worktrees-task-1"), format!("{old}--kanna-worktrees-task-gone"), format!("{old}-docs-specs"), format!("{old}-old")];
        wanted.sort();
        assert_eq!(names, wanted, "a sibling folder whose name starts the same isn't the project's, and the original's stay");
        let mut originals = files_under(&projects.join(&old), 2);
        originals.sort();
        assert_eq!(originals, [projects.join(&old).join("memory/MEMORY.md"), projects.join(&old).join("memory/notes.md"), projects.join(&old).join("s.jsonl")], "the original's folders are copied, not moved");
        assert_eq!(fs::read_to_string(projects.join(&old).join("memory/MEMORY.md")).unwrap(), "old\n");
        assert_eq!(fs::read_to_string(projects.join(format!("{new}--kanna-worktrees-task-1")).join("s.jsonl")).unwrap(), "{}\n", "a conversation is copied");
        assert_eq!(fs::read_to_string(projects.join(&new).join("memory/MEMORY.md")).unwrap(), "kept\n", "a file already there is kept");
        assert_eq!(fs::read_to_string(projects.join(&new).join("memory/notes.md")).unwrap(), "notes\n", "and the rest is copied in");
        assert_eq!(carried.kept.len(), 1, "{:?}", carried.kept);
        let rollout = fs::read_to_string(day.join("rollout-1.jsonl")).unwrap();
        assert_eq!(rollout, ours.replace(&from.display().to_string(), &to.display().to_string()));
        assert_eq!(fs::metadata(day.join("rollout-1.jsonl")).unwrap().modified().unwrap(), before, "the rollout keeps its time, which the session lookups go by");
        assert_eq!(fs::read_to_string(day.join("rollout-2.jsonl")).unwrap(), theirs);
        let db = rusqlite::Connection::open(stores.opencode.join("opencode.db")).unwrap();
        let dirs: Vec<String> = db.prepare("select directory from session order by id").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        assert_eq!(dirs, [to.display().to_string(), format!("{}-old", from.display()), format!("{}/sub", to.display())]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn claude_trusts_the_copy_when_it_trusted_the_original() {
        let dir = folder("trust");
        let (from, to) = (dir.join("work/app"), dir.join("repos/a/app"));
        let stores = Stores { claude: dir.join(".claude"), claude_config: dir.join(".claude.json"), codex: dir.join(".codex"), opencode: dir.join("opencode") };
        let config = |projects: Value| json!({ "numStartups": 5, "projects": projects });
        let read = || serde_json::from_str::<Value>(&fs::read_to_string(&stores.claude_config).unwrap()).unwrap();
        let key = |p: &Path| p.to_string_lossy().into_owned();
        let sub = from.join("docs");
        fs::write(&stores.claude_config, config(json!({ key(&from): { "hasTrustDialogAccepted": true, "allowedTools": ["Bash(make)"] }, key(&sub): { "hasTrustDialogAccepted": false }, format!("{}-old", from.display()): { "hasTrustDialogAccepted": true } })).to_string()).unwrap();
        assert!(stores.carry(&from, &to).trusted);
        let projects = read()["projects"].clone();
        assert_eq!(projects[key(&to)], json!({ "hasTrustDialogAccepted": true, "allowedTools": ["Bash(make)"] }), "the copy has the original's entry");
        assert_eq!(projects[key(&to.join("docs"))], json!({ "hasTrustDialogAccepted": false }), "and its subfolders'");
        assert_eq!(projects[key(&from)]["hasTrustDialogAccepted"], json!(true), "the original keeps its own");
        assert!(projects.get(format!("{}-old", to.display())).is_none(), "a sibling whose name starts the same isn't the project's");
        assert_eq!(read()["numStartups"], json!(5), "the rest of the file is kept");

        fs::write(&stores.claude_config, config(json!({ key(&dir.join("work")): { "hasTrustDialogAccepted": true } })).to_string()).unwrap();
        assert!(stores.carry(&from, &to).trusted);
        assert_eq!(read()["projects"][key(&to)], json!({ "hasTrustDialogAccepted": true }), "trust the original had from a folder above it is given to the copy itself");

        fs::write(&stores.claude_config, config(json!({ key(&to): { "lastCost": 1 }, key(&from): { "hasTrustDialogAccepted": true, "lastCost": 2 } })).to_string()).unwrap();
        assert!(stores.carry(&from, &to).trusted);
        assert_eq!(read()["projects"][key(&to)], json!({ "lastCost": 1, "hasTrustDialogAccepted": true }), "an entry the copy has already is kept, and trusted");

        let untrusted = config(json!({ key(&from): { "hasTrustDialogAccepted": false } })).to_string();
        fs::write(&stores.claude_config, &untrusted).unwrap();
        assert!(!stores.carry(&from, &to).trusted);
        assert_eq!(read()["projects"][key(&to)], json!({ "hasTrustDialogAccepted": false }), "a folder the user didn't trust isn't trusted in the copy");

        let linked = dir.join("dotfiles-claude.json");
        fs::write(&linked, config(json!({ key(&from): { "hasTrustDialogAccepted": true } })).to_string()).unwrap();
        fs::remove_file(&stores.claude_config).unwrap();
        std::os::unix::fs::symlink(&linked, &stores.claude_config).unwrap();
        assert!(stores.carry(&from, &to).trusted);
        assert!(fs::symlink_metadata(&stores.claude_config).unwrap().file_type().is_symlink(), "a linked config stays a link");
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&linked, fs::Permissions::from_mode(0o600)).unwrap();
        fs::write(&linked, config(json!({ key(&from): { "hasTrustDialogAccepted": true } })).to_string()).unwrap();
        assert!(stores.carry(&from, &to).trusted);
        assert_eq!(fs::metadata(&linked).unwrap().permissions().mode() & 0o777, 0o600, "the rewritten file keeps the original's mode");
        assert_eq!(read()["projects"][key(&to)]["hasTrustDialogAccepted"], json!(true), "and the file it names is written");

        fs::remove_file(&stores.claude_config).unwrap();
        assert!(!stores.carry(&from, &to).trusted);
        assert!(!stores.claude_config.exists(), "no Claude config, nothing written");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn kanna_db_follows_the_copy() {
        let dir = folder("db");
        let db = Db::open(&dir).unwrap();
        let row = |id: &str, repo: &str, folder: &str| crate::db::Row { id: id.into(), repo: repo.into(), place: crate::db::Place::Shelf, terminal: None, made_at: 1.0, doc: json!({ "name": id, "folder": folder }) };
        db.put(&row("task-00000001", "/w/app", "/w/app/.kanna-worktrees/task-00000001"), None).unwrap();
        db.put(&row("task-00000002", "/w/app-old", "/w/app-old/.kanna-worktrees/task-00000002"), None).unwrap();
        db.put_message("task-00000001", "/w/app", "user", "hi", None, None).unwrap();
        db.touch_project("/w/app").unwrap();
        db.touch_project("/r/a/app").unwrap();
        db.put_planner("/w/app", &json!({ "agent": "claude", "session": "s" })).unwrap();
        db.never_import("/w/app").unwrap();
        db.never_import("/w/app-old").unwrap();
        assert!(db.never_imports("/w/app").unwrap() && !db.never_imports("/w/other").unwrap());
        db.relocate("/w/app", "/r/a/app").unwrap();
        let tasks = db.tasks().unwrap();
        let of = |id: &str| tasks.iter().find(|t| t.id == id).cloned().unwrap();
        assert_eq!((of("task-00000001").repo, of("task-00000001").doc["folder"].clone()), ("/r/a/app".into(), json!("/r/a/app/.kanna-worktrees/task-00000001")));
        assert_eq!(of("task-00000001").doc["name"], json!("task-00000001"), "the rest of the task is kept");
        assert_eq!(of("task-00000002").repo, "/w/app-old", "a folder whose name starts the same is left alone");
        assert_eq!(db.messages(None).unwrap()[0].repo, "/r/a/app");
        assert_eq!(db.projects().unwrap().iter().map(|(p, _)| p.as_str()).collect::<Vec<_>>(), ["/r/a/app"], "the project's recent entry replaces a stale one at its place");
        assert_eq!(db.planner("/r/a/app").unwrap(), Some(json!({ "agent": "claude", "session": "s" })), "the planner comes back to its conversation");
        assert_eq!(db.planner("/w/app").unwrap(), None);
        assert!(!db.never_imports("/w/app").unwrap() && db.never_imports("/w/app-old").unwrap(), "importing clears never");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn what_still_names_the_old_path_is_listed() {
        let dir = folder("mentions");
        let home = dir.join("home");
        let to = home.join(".kanna-v4/repos/a/app");
        repo(&to, None);
        fs::create_dir_all(home.join(".claude/projects/x")).unwrap();
        fs::create_dir_all(home.join(".agents/skills/s")).unwrap();
        fs::write(home.join(".claude/CLAUDE.md"), "# Me\n\nWork in ~/work/app.\n").unwrap();
        fs::write(home.join(".claude/projects/x/MEMORY.md"), "~/work/app\n").unwrap();
        fs::write(home.join(".agents/skills/s/SKILL.md"), "ok\nrun $HOME/work/app/x.sh\n").unwrap();
        fs::write(home.join(".zshrc"), format!("cd {}\n", home.join("work/app").display())).unwrap();
        fs::write(to.join("build.sh"), "cd ~/work/app/sub\n").unwrap();
        let mut found = mentions(&home, &to, &home.join("work/app"));
        found.sort();
        assert_eq!(found, ["~/.agents/skills/s/SKILL.md:2", "~/.claude/CLAUDE.md:3", "~/.kanna-v4/repos/a/app/build.sh:1", "~/.zshrc:1"].map(|f| f.replace("~", &tilde(&home))));
        fs::remove_dir_all(&dir).unwrap();
    }
}
