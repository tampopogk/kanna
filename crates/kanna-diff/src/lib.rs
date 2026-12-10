pub mod patch;

use patch::{File, Fold, Status};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

pub const PINNED: [&str; 8] = ["-c", "core.quotepath=false", "-c", "diff.noprefix=false", "-c", "diff.mnemonicPrefix=false", "-c", "core.fsmonitor=false"];
pub const FORMAT: [&str; 5] = ["--no-color", "--no-ext-diff", "--no-textconv", "--src-prefix=a/", "--dst-prefix=b/"];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Diff {
    pub folder: String,
    pub args: Vec<String>,
    pub top: String,
    pub git_dir: String,
    pub common_dir: String,
    pub files: Vec<File>,
    pub error: Option<String>,
    pub bound: Option<Bound>,
}

impl Diff {
    pub fn command(&self) -> String {
        std::iter::once("git diff").chain(self.args.iter().map(String::as_str)).collect::<Vec<_>>().join(" ")
    }

    pub fn to_json(&self) -> Value {
        let added: u32 = self.files.iter().map(|f| f.added).sum();
        let removed: u32 = self.files.iter().map(|f| f.removed).sum();
        json!({
            "folder": self.folder, "args": self.args, "command": self.command(), "top": self.top,
            "files": self.files.iter().map(File::to_json).collect::<Vec<_>>(),
            "added": added, "removed": removed, "error": self.error,
            "bound": self.bound.as_ref().map(Bound::to_json),
        })
    }
}

pub fn git(args: &[&str], folder: &str, input: Option<&[u8]>) -> Result<Vec<u8>, String> {
    let mut command = Command::new("git");
    command
        .args(PINNED)
        .args(args)
        .current_dir(folder)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_PAGER", "cat")
        .env("LC_ALL", "C")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|e| format!("can't run git in {folder}: {e}"))?;
    if let (Some(input), Some(mut stdin)) = (input, child.stdin.take()) {
        let input = input.to_vec();
        std::thread::spawn(move || {
            let _ = stdin.write_all(&input);
        });
    }
    let out = child.wait_with_output().map_err(|e| format!("git failed: {e}"))?;
    if !out.status.success() {
        let message = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if message.is_empty() { format!("git exited with {}", out.status) } else { message });
    }
    Ok(out.stdout)
}

fn text(args: &[&str], folder: &str) -> Result<String, String> {
    git(args, folder, None).map(|out| String::from_utf8_lossy(&out).into_owned())
}

pub fn options(args: &[String]) -> &[String] {
    match args.iter().position(|a| a == "--") {
        Some(i) => &args[..i],
        None => args,
    }
}

pub fn pathspecs(args: &[String]) -> &[String] {
    match args.iter().position(|a| a == "--") {
        Some(i) => &args[i + 1..],
        None => &[],
    }
}

pub fn shows_worktree(args: &[String], folder: &str) -> bool {
    let options = options(args);
    if options.iter().any(|a| a == "--staged" || a == "--cached" || a == "--no-index") {
        return false;
    }
    let mut query = vec!["rev-parse", "--revs-only", "--no-flags"];
    query.extend(options.iter().map(String::as_str));
    text(&query, folder).map(|out| out.lines().filter(|l| !l.is_empty()).count() <= 1).unwrap_or(true)
}

fn diff_args<'a>(extra: &[&'a str], args: &'a [String]) -> Vec<&'a str> {
    let mut out = vec!["diff"];
    out.extend(FORMAT);
    out.extend(extra);
    out.extend(args.iter().map(String::as_str));
    out
}

pub const MAX_FILES: usize = 1_000;
pub const MAX_FILE_BYTES: u64 = 1 << 20;
pub const MAX_BYTES: usize = 4 << 20;
pub const MAX_LISTED: usize = 50_000;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bound {
    pub files: usize,
    pub bytes: u64,
    pub why: String,
    pub folder: Option<(String, usize)>,
    pub unlisted: usize,
}

impl Bound {
    pub fn message(&self) -> String {
        let mut out = format!("{} files, {}: showing the list; open a file to see its diff ({}).", patch::thousands(self.files as u64), patch::size(self.bytes), self.why);
        if self.unlisted > 0 {
            out.push_str(&format!(" The list stops at {} files.", patch::thousands(MAX_LISTED as u64)));
        }
        if let Some((folder, files)) = &self.folder {
            out.push_str(&format!(" {} of them are in {folder}/: a build folder or package store may have been committed.", patch::thousands(*files as u64)));
        }
        out
    }

    pub fn to_json(&self) -> Value {
        json!({
            "files": self.files, "bytes": self.bytes, "why": self.why, "unlisted": self.unlisted,
            "folder": self.folder.as_ref().map(|f| f.0.clone()), "folderFiles": self.folder.as_ref().map(|f| f.1),
            "message": self.message(),
        })
    }
}

pub fn load(folder: &str, args: &[String], show: &HashSet<String>) -> Diff {
    let mut diff = Diff { folder: folder.into(), args: args.to_vec(), ..Default::default() };
    if let Err(error) = fill(&mut diff, show) {
        diff.error = Some(error);
        diff.files.clear();
        diff.bound = None;
    }
    diff
}

struct Raw {
    status: Status,
    old: String,
    new: String,
}

fn raw(text: &str) -> HashMap<String, Raw> {
    let mut out = HashMap::new();
    let mut fields = text.split('\0');
    while let Some(head) = fields.next() {
        let head = head.trim_start_matches('\n');
        let Some(head) = head.strip_prefix(':') else { continue };
        let parts: Vec<&str> = head.split(' ').collect();
        if parts.len() < 5 {
            continue;
        }
        let letter = parts[4].chars().next().unwrap_or('M');
        if matches!(letter, 'R' | 'C') {
            let _ = fields.next();
        }
        let Some(path) = fields.next() else { break };
        let status = match letter {
            'A' | 'C' => Status::Added,
            'D' => Status::Deleted,
            'R' => Status::Renamed,
            _ => Status::Modified,
        };
        out.insert(path.to_string(), Raw { status, old: parts[2].into(), new: parts[3].into() });
    }
    out
}

fn blob_sizes(oids: &[&str], top: &str) -> HashMap<String, u64> {
    if oids.is_empty() {
        return HashMap::new();
    }
    let mut input = oids.join("\n").into_bytes();
    input.push(b'\n');
    let Ok(out) = git(&["cat-file", "--batch-check=%(objectname) %(objectsize)"], top, Some(&input)) else { return HashMap::new() };
    String::from_utf8_lossy(&out)
        .lines()
        .filter_map(|line| {
            let (oid, size) = line.split_once(' ')?;
            Some((oid.to_string(), size.parse().ok()?))
        })
        .collect()
}

fn unset(oid: &str) -> bool {
    oid.bytes().all(|b| b == b'0')
}

pub fn capped(args: &[&str], folder: &str, cap: usize) -> Result<Option<Vec<u8>>, String> {
    use std::io::Read;
    let mut child = Command::new("git")
        .args(PINNED)
        .args(args)
        .current_dir(folder)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_PAGER", "cat")
        .env("LC_ALL", "C")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("can't run git in {folder}: {e}"))?;
    let mut stderr = child.stderr.take();
    let errors = std::thread::spawn(move || {
        let mut text = Vec::new();
        if let Some(stderr) = stderr.as_mut() {
            let _ = stderr.read_to_end(&mut text);
        }
        text
    });
    let mut stdout = child.stdout.take().ok_or("git gave no output")?;
    let mut out = Vec::new();
    let mut chunk = vec![0u8; 64 << 10];
    loop {
        let n = stdout.read(&mut chunk).map_err(|e| format!("git failed: {e}"))?;
        if n == 0 {
            break;
        }
        out.extend_from_slice(&chunk[..n]);
        if out.len() > cap {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(None);
        }
    }
    let status = child.wait().map_err(|e| format!("git failed: {e}"))?;
    let errors = errors.join().unwrap_or_default();
    if !status.success() {
        let message = String::from_utf8_lossy(&errors).trim().to_string();
        return Err(if message.is_empty() { format!("git exited with {status}") } else { message });
    }
    Ok(Some(out))
}

fn fill(diff: &mut Diff, show: &HashSet<String>) -> Result<(), String> {
    let folder = diff.folder.clone();
    let args = diff.args.clone();
    let dirs = text(&["rev-parse", "--path-format=absolute", "--show-toplevel", "--git-dir", "--git-common-dir"], &folder)?;
    let mut dirs = dirs.lines();
    diff.top = dirs.next().unwrap_or_default().into();
    diff.git_dir = dirs.next().unwrap_or_default().into();
    diff.common_dir = dirs.next().unwrap_or_default().into();
    let top = if diff.top.is_empty() { folder.clone() } else { diff.top.clone() };
    let stats = patch::numstat(&text(&diff_args(&["--numstat", "-z"], &args), &folder)?);
    let raws = raw(&text(&diff_args(&["--raw", "-z", "--no-abbrev"], &args), &folder)?);
    let oids: Vec<&str> = raws.values().flat_map(|r| [r.old.as_str(), r.new.as_str()]).filter(|o| !unset(o)).collect::<HashSet<_>>().into_iter().collect();
    let blobs = blob_sizes(&oids, &top);
    let generated = generated(&stats.iter().map(|s| s.path.as_str()).collect::<Vec<_>>(), &diff.top)?;
    for stat in &stats {
        let mut file = File::new(&stat.path, Status::Modified);
        file.added = stat.added;
        file.removed = stat.removed;
        file.binary = stat.binary;
        file.old_path = stat.old_path.clone();
        if let Some(r) = raws.get(&stat.path) {
            file.status = r.status;
            let new = match r.status {
                Status::Deleted => 0,
                _ if unset(&r.new) => std::fs::metadata(Path::new(&top).join(&stat.path)).map(|m| m.len()).unwrap_or(0),
                _ => blobs.get(&r.new).copied().unwrap_or(0),
            };
            let old = if r.status == Status::Added { 0 } else { blobs.get(&r.old).copied().unwrap_or(0) };
            file.size = Some(old.max(new));
        }
        if file.old_path.is_some() && file.status == Status::Modified {
            file.status = Status::Renamed;
        }
        match file.size {
            Some(size) if size > MAX_FILE_BYTES => file.fold = Some(Fold::Size(size)),
            _ if !stat.binary && !show.contains(&stat.path) => file.fold = patch::fold(&stat.path, stat.added, stat.removed, generated.contains(&stat.path)),
            _ => {}
        }
        diff.files.push(file);
    }
    let tracked = diff.files.len();
    if shows_worktree(&args, &folder) {
        let mut query = vec!["ls-files", "--others", "--exclude-standard", "--full-name", "-z", "--"];
        query.extend(pathspecs(&args).iter().map(String::as_str));
        for path in text(&query, &folder)?.split('\0').filter(|p| !p.is_empty()) {
            let full = Path::new(&top).join(path);
            let size = std::fs::metadata(&full).map(|m| m.len()).unwrap_or(0);
            if size > MAX_FILE_BYTES {
                let mut file = File::new(path, Status::Added);
                file.untracked = true;
                file.size = Some(size);
                file.fold = Some(Fold::Size(size));
                diff.files.push(file);
                continue;
            }
            let data = std::fs::read(&full).unwrap_or_default();
            let mut file = patch::untracked(path, &data);
            file.size = Some(size);
            if !show.contains(path) && !file.binary {
                if let Some(fold) = patch::fold(path, file.added, 0, false) {
                    file.fold = Some(fold);
                    file.hunks.clear();
                }
            }
            diff.files.push(file);
        }
    }
    let readable = |f: &File| f.fold.is_none() && !f.binary;
    let untracked_bytes: usize = diff.files[tracked..].iter().filter(|f| readable(f)).flat_map(|f| &f.hunks).flat_map(|h| &h.lines).map(|l| l.text.len() + 1).sum();
    let over_bytes = || format!("over {} of changes", patch::size(MAX_BYTES as u64));
    let mut why = None;
    if diff.files.len() > MAX_FILES {
        why = Some(format!("over {} files", patch::thousands(MAX_FILES as u64)));
    } else if untracked_bytes > MAX_BYTES {
        why = Some(over_bytes());
    } else if diff.files[..tracked].iter().any(readable) {
        let mut patch_args = args.clone();
        if diff.files[..tracked].iter().any(|f| !readable(f)) {
            if !patch_args.iter().any(|a| a == "--") {
                patch_args.push("--".into());
            }
            if pathspecs(&patch_args).is_empty() {
                patch_args.push(":(top)".into());
            }
            patch_args.extend(diff.files[..tracked].iter().filter(|f| !readable(f)).map(|f| format!(":(top,exclude,literal){}", f.path)));
        }
        match capped(&diff_args(&[], &patch_args), &folder, MAX_BYTES - untracked_bytes)? {
            Some(bytes) => merge(&mut diff.files[..tracked], patch::parse(&String::from_utf8_lossy(&bytes))),
            None => why = Some(over_bytes()),
        }
    }
    let Some(why) = why else { return Ok(()) };
    for file in diff.files.iter_mut() {
        file.hunks.clear();
        if file.fold.is_none() && !file.binary && !show.contains(&file.path) {
            file.fold = Some(Fold::Listed);
        }
    }
    let shown: Vec<String> = diff.files[..tracked].iter().filter(|f| readable(f)).map(|f| format!(":(top,literal){}", f.path)).collect();
    if !shown.is_empty() {
        let mut shown_args = options(&args).to_vec();
        shown_args.push("--".into());
        shown_args.extend(shown);
        match capped(&diff_args(&[], &shown_args), &folder, MAX_BYTES)? {
            Some(bytes) => merge(&mut diff.files[..tracked], patch::parse(&String::from_utf8_lossy(&bytes))),
            None => diff.files[..tracked].iter_mut().filter(|f| f.fold.is_none() && !f.binary).for_each(|f| f.fold = Some(Fold::Listed)),
        }
    }
    let mut left = MAX_BYTES;
    for file in diff.files[tracked..].iter_mut().filter(|f| f.fold.is_none() && !f.binary) {
        let data = std::fs::read(Path::new(&top).join(&file.path)).unwrap_or_default();
        if data.len() > left {
            file.fold = Some(Fold::Listed);
            continue;
        }
        left -= data.len();
        file.hunks = patch::untracked(&file.path, &data).hunks;
    }
    let bytes = diff.files.iter().filter_map(|f| f.size).sum();
    let total = diff.files.len();
    let folder = bulk(&diff.files);
    diff.files.truncate(MAX_LISTED);
    diff.bound = Some(Bound { files: total, bytes, why, folder, unlisted: total.saturating_sub(MAX_LISTED) });
    Ok(())
}

fn merge(files: &mut [File], parsed: Vec<File>) {
    let mut by_path: HashMap<String, File> = parsed.into_iter().map(|f| (f.path.clone(), f)).collect();
    for file in files.iter_mut() {
        if let Some(read) = by_path.remove(&file.path) {
            file.hunks = read.hunks;
            file.binary |= read.binary;
        }
    }
}

fn bulk(files: &[File]) -> Option<(String, usize)> {
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for file in files {
        if let Some((first, _)) = file.path.split_once('/') {
            *counts.entry(first).or_default() += 1;
        }
    }
    let (folder, count) = counts.into_iter().max_by_key(|(name, count)| (*count, std::cmp::Reverse(*name)))?;
    (count * 2 > files.len()).then(|| (folder.to_string(), count))
}

fn generated(paths: &[&str], top: &str) -> Result<HashSet<String>, String> {
    if paths.is_empty() {
        return Ok(HashSet::new());
    }
    let mut input = paths.join("\0").into_bytes();
    input.push(0);
    let out = git(&["check-attr", "-z", "--stdin", "linguist-generated"], top, Some(&input))?;
    let out = String::from_utf8_lossy(&out);
    let fields: Vec<&str> = out.split('\0').collect();
    Ok(fields.chunks(3).filter(|c| c.len() == 3 && (c[2] == "true" || c[2] == "set")).map(|c| c[0].to_string()).collect())
}

pub fn ignored(paths: &[String], top: &str) -> HashSet<String> {
    if paths.is_empty() {
        return HashSet::new();
    }
    let mut input = paths.join("\0").into_bytes();
    input.push(0);
    match git(&["check-ignore", "-z", "--stdin"], top, Some(&input)) {
        Ok(out) => String::from_utf8_lossy(&out).split('\0').filter(|p| !p.is_empty()).map(String::from).collect(),
        Err(_) => HashSet::new(),
    }
}
