pub mod clone;

use crate::project_import::{claude_name, json_paths, Stores};
use kanna_mux::json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, BufWriter, Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Component, Path, PathBuf};

pub const BUNDLE: &str = "main.bundle";

const HEADER_MAX: u64 = 16 << 20;

const DEPTH: usize = 6;

#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub name: String,
    pub source: PathBuf,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Held {
    pub dir: PathBuf,
    pub names: Vec<String>,
}

impl Held {
    pub fn bundle(&self) -> Option<PathBuf> {
        self.names.iter().any(|n| n == BUNDLE).then(|| self.dir.join(BUNDLE))
    }

    fn session(&self) -> impl Iterator<Item = &String> {
        self.names.iter().filter(|n| *n != BUNDLE)
    }
}

pub fn valid_id(session: &str) -> bool {
    session.len() <= 64 && session.starts_with(|c: char| c.is_ascii_alphanumeric()) && session.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

fn root(stores: &Stores, agent: &str, repo: &Path) -> Result<PathBuf, String> {
    match agent {
        "claude" => Ok(stores.claude.join("projects").join(claude_name(repo))),
        "codex" => Ok(stores.codex.join("sessions")),
        other => Err(format!("{other} keeps no conversation Kanna can move")),
    }
}

fn under(root: &Path, dir: &Path, depth: usize, found: &mut Vec<Part>) -> Result<(), String> {
    let listed = fs::read_dir(dir).map_err(|e| format!("can't read {}: {e}", dir.display()))?;
    for entry in listed {
        let entry = entry.map_err(|e| format!("can't read {}: {e}", dir.display()))?;
        let kind = entry.file_type().map_err(|e| format!("can't read {}: {e}", entry.path().display()))?;
        if kind.is_dir() && depth > 0 {
            under(root, &entry.path(), depth - 1, found)?;
        } else if kind.is_file() {
            found.push(part(root, entry.path())?);
        }
    }
    Ok(())
}

fn part(root: &Path, source: PathBuf) -> Result<Part, String> {
    let name = source.strip_prefix(root).ok().and_then(Path::to_str).ok_or_else(|| format!("can't name {}", source.display()))?;
    Ok(Part { name: name.to_string(), source: source.clone() })
}

pub fn parts(stores: &Stores, agent: &str, repo: &Path, session: &str) -> Result<Vec<Part>, String> {
    if !valid_id(session) {
        return Err(format!("\"{session}\" isn't a session's ID"));
    }
    let root = root(stores, agent, repo)?;
    let mut found = vec![];
    if agent == "claude" {
        let transcript = root.join(format!("{session}.jsonl"));
        if transcript.is_file() {
            found.push(part(&root, transcript)?);
            let beside = root.join(session);
            if beside.is_dir() {
                under(&root, &beside, DEPTH, &mut found)?;
            }
        }
    } else if root.is_dir() {
        under(&root, &root, DEPTH, &mut found)?;
        let ending = format!("-{session}.jsonl");
        found.retain(|p| p.source.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("rollout-") && n.ends_with(&ending)));
    }
    if found.is_empty() {
        return Err(format!("{agent} has no conversation {session} for {}", repo.display()));
    }
    found.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(found)
}

fn copy(from: &mut impl Read, to: &mut impl Write) -> std::io::Result<(u64, String)> {
    let (mut hash, mut size, mut buffer) = (Sha256::new(), 0, vec![0; 1 << 16]);
    loop {
        let read = from.read(&mut buffer)?;
        if read == 0 {
            return Ok((size, format!("{:x}", hash.finalize())));
        }
        hash.update(&buffer[..read]);
        to.write_all(&buffer[..read])?;
        size += read as u64;
    }
}

fn private(file: &Path) -> std::io::Result<File> {
    if let Some(dir) = file.parent() {
        fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    }
    OpenOptions::new().write(true).create_new(true).mode(0o600).open(file)
}

pub fn pack(parts: &[Part], out: &Path) -> Result<(), String> {
    let failed = |what: &Path, e: std::io::Error| format!("can't pack {}: {e}", what.display());
    let mut listed = vec![];
    for part in parts {
        let mut source = File::open(&part.source).map_err(|e| failed(&part.source, e))?;
        let (size, sha256) = copy(&mut source, &mut std::io::sink()).map_err(|e| failed(&part.source, e))?;
        listed.push(json!({ "name": part.name, "size": size, "sha256": sha256 }));
    }
    let _ = fs::remove_file(out);
    let mut file = BufWriter::new(private(out).map_err(|e| failed(out, e))?);
    writeln!(file, "{}", json!({ "files": listed })).map_err(|e| failed(out, e))?;
    for (part, listed) in parts.iter().zip(&listed) {
        let mut source = File::open(&part.source).map_err(|e| failed(&part.source, e))?;
        let (_, sha256) = copy(&mut source, &mut file).map_err(|e| failed(&part.source, e))?;
        if listed["sha256"] != json!(sha256) {
            return Err(format!("{} changed while it was packed", part.source.display()));
        }
    }
    file.into_inner().map_err(|e| failed(out, e.into_error()))?.sync_all().map_err(|e| failed(out, e))
}

fn safe(name: &str) -> bool {
    !name.is_empty() && Path::new(name).components().all(|c| matches!(c, Component::Normal(_)))
}

pub fn hold(package: &Path, dir: &Path) -> Result<Held, String> {
    let _ = fs::remove_dir_all(dir);
    let held = held(package, dir);
    if held.is_err() {
        let _ = fs::remove_dir_all(dir);
    }
    held
}

fn held(package: &Path, dir: &Path) -> Result<Held, String> {
    let mut file = BufReader::new(File::open(package).map_err(|e| format!("can't read the package: {e}"))?);
    let mut header = String::new();
    file.by_ref().take(HEADER_MAX).read_line(&mut header).map_err(|e| format!("can't read the package: {e}"))?;
    let header: Value = serde_json::from_str(&header).map_err(|_| "the package has no list of its files".to_string())?;
    let mut names = vec![];
    for listed in header["files"].as_array().into_iter().flatten() {
        let (Some(name), Some(size), Some(sha256)) = (listed["name"].as_str(), listed["size"].as_u64(), listed["sha256"].as_str()) else { return Err("the package's list is damaged".into()) };
        if !safe(name) {
            return Err(format!("the package names a file outside its folder: {name}"));
        }
        let to = dir.join(name);
        let mut out = private(&to).map_err(|e| format!("can't write {}: {e}", to.display()))?;
        let (came, sum) = copy(&mut file.by_ref().take(size), &mut out).map_err(|e| format!("can't write {}: {e}", to.display()))?;
        if came != size || sum != sha256 {
            return Err(format!("{name} came damaged"));
        }
        names.push(name.to_string());
    }
    if names.iter().all(|n| n == BUNDLE) {
        return Err("the package has no conversation".into());
    }
    if file.read(&mut [0]).map_err(|e| format!("can't read the package: {e}"))? > 0 {
        return Err("the package is longer than its list".into());
    }
    Ok(Held { dir: dir.to_path_buf(), names })
}

fn belongs(agent: &str, session: &str, name: &str) -> bool {
    match agent {
        "claude" => name == format!("{session}.jsonl") || name.starts_with(&format!("{session}/")),
        _ => name.rsplit('/').next().is_some_and(|n| n.starts_with("rollout-") && n.ends_with(&format!("-{session}.jsonl"))),
    }
}

pub fn install(held: &Held, stores: &Stores, agent: &str, session: &str, from: &Path, repo: &Path, aside: &Path) -> Result<(), String> {
    if !valid_id(session) {
        return Err(format!("\"{session}\" isn't a session's ID"));
    }
    if let Some(other) = held.session().find(|n| !belongs(agent, session, n)) {
        return Err(format!("the package holds {other}, which isn't the conversation's"));
    }
    if let Ok(mine) = parts(stores, agent, repo, session) {
        put_aside(&mine, aside)?;
    }
    let root = root(stores, agent, repo)?;
    for name in held.session() {
        let (source, to) = (held.dir.join(name), root.join(name));
        let failed = |e: std::io::Error| format!("can't write {}: {e}", to.display());
        let mut out = private(&to).map_err(failed)?;
        if agent == "codex" {
            let text = fs::read_to_string(&source).map_err(|e| format!("can't read {name}: {e}"))?;
            out.write_all(json_paths(&text, "cwd", from, repo).unwrap_or(text).as_bytes()).map_err(failed)?;
        } else {
            std::io::copy(&mut File::open(&source).map_err(|e| format!("can't read {name}: {e}"))?, &mut out).map_err(failed)?;
        }
        out.sync_all().map_err(failed)?;
    }
    Ok(())
}

pub fn put_aside(parts: &[Part], aside: &Path) -> Result<(), String> {
    let staged = aside.with_extension("new");
    let _ = fs::remove_dir_all(&staged);
    for part in parts {
        let to = staged.join(&part.name);
        let mut out = private(&to).map_err(|e| format!("can't write {}: {e}", to.display()))?;
        let mut source = File::open(&part.source).map_err(|e| format!("can't read {}: {e}", part.source.display()))?;
        std::io::copy(&mut source, &mut out).and_then(|_| out.sync_all()).map_err(|e| format!("can't write {}: {e}", to.display()))?;
    }
    let _ = fs::remove_dir_all(aside);
    fs::rename(&staged, aside).map_err(|e| format!("can't keep {}: {e}", aside.display()))?;
    for part in parts {
        fs::remove_file(&part.source).map_err(|e| format!("can't take {} away: {e}", part.source.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "11111111-2222-4333-8444-555555555555";

    struct Lab {
        dir: PathBuf,
    }

    impl Lab {
        fn new(name: &str) -> Lab {
            let dir = std::env::temp_dir().join(format!("kanna-session-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Lab { dir }
        }

        fn stores(&self, user: &str) -> Stores {
            let home = self.dir.join(user);
            Stores { claude: home.join(".claude"), claude_config: home.join(".claude.json"), codex: home.join(".codex"), opencode: home.join("opencode") }
        }

        fn repo(&self, user: &str) -> PathBuf {
            self.dir.join(user).join(".kanna-v4/repos/team/notes")
        }

        fn write(&self, file: &Path, text: &str) {
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        }

        fn claude(&self, user: &str, text: &str) -> PathBuf {
            let folder = self.stores(user).claude.join("projects").join(claude_name(&self.repo(user)));
            self.write(&folder.join(format!("{ID}.jsonl")), text);
            self.write(&folder.join(ID).join("tool-results/big.txt"), "big");
            self.write(&folder.join("99999999-2222-4333-8444-555555555555.jsonl"), "another");
            folder
        }

        fn moved(&self, agent: &str) -> Result<Held, String> {
            let package = self.dir.join("out/move.bin");
            pack(&parts(&self.stores("alice"), agent, &self.repo("alice"), ID)?, &package)?;
            hold(&package, &self.dir.join("held"))
        }
    }

    impl Drop for Lab {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn a_session_id_is_never_a_flag_or_a_path() {
        assert!(valid_id("71cdbd3d-c59e-4961-bfba-2a5fedc00000"));
        for bad in ["", "-r", "--dangerously-skip-permissions", "../x", "a/b", "a b", "a;b"] {
            assert!(!valid_id(bad), "{bad}");
        }
    }

    #[test]
    fn a_claude_conversation_arrives_unchanged_in_the_folder_named_for_the_new_path() {
        let lab = Lab::new("claude");
        let text = format!("{{\"cwd\":\"{}\"}}\n", lab.repo("alice").display());
        lab.claude("alice", &text);
        let held = lab.moved("claude").unwrap();
        assert_eq!(held.names, [format!("{ID}.jsonl"), format!("{ID}/tool-results/big.txt")], "only its own files");
        install(&held, &lab.stores("bob"), "claude", ID, &lab.repo("alice"), &lab.repo("bob"), &lab.dir.join("aside")).unwrap();
        let there = lab.stores("bob").claude.join("projects").join(claude_name(&lab.repo("bob")));
        assert_eq!(fs::read_to_string(there.join(format!("{ID}.jsonl"))).unwrap(), text);
        assert_eq!(fs::read_to_string(there.join(ID).join("tool-results/big.txt")).unwrap(), "big");
        assert!(!lab.dir.join("aside").exists(), "nothing was there to put aside");
    }

    #[test]
    fn a_codex_rollout_arrives_naming_the_new_path() {
        let lab = Lab::new("codex");
        let name = format!("2026/12/26/rollout-2026-12-26T10-00-00-{ID}.jsonl");
        let text = format!("{{\"payload\":{{\"cwd\":\"{}\"}}}}\n{{\"text\":\"in {}\"}}\n", lab.repo("alice").display(), lab.repo("alice").display());
        lab.write(&lab.stores("alice").codex.join("sessions").join(&name), &text);
        lab.write(&lab.stores("alice").codex.join("sessions/2026/12/26/rollout-2026-12-26T11-00-00-other.jsonl"), "other");
        let held = lab.moved("codex").unwrap();
        assert_eq!(held.names, [name.clone()]);
        install(&held, &lab.stores("bob"), "codex", ID, &lab.repo("alice"), &lab.repo("bob"), &lab.dir.join("aside")).unwrap();
        let came = fs::read_to_string(lab.stores("bob").codex.join("sessions").join(&name)).unwrap();
        assert_eq!(came, format!("{{\"payload\":{{\"cwd\":\"{}\"}}}}\n{{\"text\":\"in {}\"}}\n", lab.repo("bob").display(), lab.repo("alice").display()), "only cwd changes, not what was said");
    }

    #[test]
    fn a_damaged_or_cut_off_package_is_refused_and_leaves_nothing() {
        let lab = Lab::new("damaged");
        lab.claude("alice", "one\ntwo\n");
        lab.moved("claude").unwrap();
        let package = lab.dir.join("out/move.bin");
        let whole = fs::read(&package).unwrap();
        let mut flipped = whole.clone();
        *flipped.last_mut().unwrap() ^= 1;
        let mut longer = whole.clone();
        longer.push(b'x');
        for (bytes, why) in [(&whole[..whole.len() - 2], "damaged"), (&flipped[..], "damaged"), (&longer[..], "longer"), (&b"not a package"[..], "no list")] {
            fs::write(&package, bytes).unwrap();
            let error = hold(&package, &lab.dir.join("held")).unwrap_err();
            assert!(error.contains(why), "{error}");
            assert!(!lab.dir.join("held").exists());
        }
    }

    #[test]
    fn a_package_writes_only_its_own_conversation() {
        let lab = Lab::new("outside");
        let package = lab.dir.join("evil.bin");
        for name in ["../x", "/etc/x", ""] {
            fs::write(&package, format!("{}\n", json!({ "files": [{ "name": name, "size": 0, "sha256": "" }] }))).unwrap();
            assert!(hold(&package, &lab.dir.join("held")).unwrap_err().contains("outside"), "{name}");
        }
        let held = Held { dir: lab.dir.join("held"), names: vec!["settings.json".into()] };
        assert!(install(&held, &lab.stores("bob"), "claude", ID, &lab.repo("alice"), &lab.repo("bob"), &lab.dir.join("aside")).unwrap_err().contains("isn't the conversation's"));
        assert!(!valid_id("../x") && !valid_id("") && valid_id(ID));
    }

    #[test]
    fn a_copy_already_there_is_put_aside_and_a_conversation_put_aside_is_gone_from_its_agent() {
        let lab = Lab::new("aside");
        lab.claude("alice", "newer\n");
        let there = lab.claude("bob", "older\n");
        let held = lab.moved("claude").unwrap();
        let aside = lab.dir.join("aside");
        install(&held, &lab.stores("bob"), "claude", ID, &lab.repo("alice"), &lab.repo("bob"), &aside).unwrap();
        assert_eq!(fs::read_to_string(there.join(format!("{ID}.jsonl"))).unwrap(), "newer\n");
        assert_eq!(fs::read_to_string(aside.join(format!("{ID}.jsonl"))).unwrap(), "older\n");
        put_aside(&parts(&lab.stores("alice"), "claude", &lab.repo("alice"), ID).unwrap(), &aside).unwrap();
        assert_eq!(fs::read_to_string(aside.join(format!("{ID}.jsonl"))).unwrap(), "newer\n", "the last one is kept");
        assert!(parts(&lab.stores("alice"), "claude", &lab.repo("alice"), ID).is_err());
    }
}
