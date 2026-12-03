use kanna_diff::patch::{Fold, Kind, Status};
use kanna_diff::{git, ignored, load};
use std::collections::HashSet;
use std::fs;

fn repo(name: &str) -> String {
    let folder = std::env::temp_dir().join(format!("kanna-diff-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    let folder = folder.canonicalize().unwrap().to_string_lossy().into_owned();
    let run = |args: &[&str]| {
        let mut all = vec!["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"];
        all.extend(args);
        git(&all, &folder, None).unwrap();
    };
    let write = |path: &str, text: &str| fs::write(format!("{folder}/{path}"), text).unwrap();
    run(&["init", "-q", "-b", "main"]);
    write("a.txt", "one\ntwo\nthree\n");
    write("Cargo.lock", "x\n");
    write(".gitignore", "target/\n");
    run(&["add", "."]);
    run(&["commit", "-qm", "first"]);
    run(&["checkout", "-qb", "task"]);
    write("a.txt", "one\n2\nthree\n");
    run(&["commit", "-qam", "second"]);
    write("a.txt", "one\n2\nthree\nfour\n");
    write("Cargo.lock", "x\ny\n");
    write("b.txt", "new\n");
    fs::create_dir_all(format!("{folder}/target")).unwrap();
    write("target/out", "built\n");
    folder
}

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

fn paths(diff: &kanna_diff::Diff) -> Vec<&str> {
    diff.files.iter().map(|f| f.path.as_str()).collect()
}

#[test]
fn the_tasks_changes_against_main_come_with_untracked_files_and_lock_files_folded() {
    let folder = repo("task");
    let diff = load(&folder, &args(&["--merge-base", "main"]), &HashSet::new());
    assert_eq!(diff.error, None);
    assert_eq!(diff.command(), "git diff --merge-base main");
    assert_eq!(diff.top, folder);
    assert_eq!(paths(&diff), ["Cargo.lock", "a.txt", "b.txt"]);
    assert_eq!(diff.files[0].fold, Some(Fold::LockFile));
    assert!(diff.files[0].hunks.is_empty());
    let changed: Vec<&str> = diff.files[1].hunks.iter().flat_map(|h| &h.lines).filter(|l| l.kind != Kind::Context).map(|l| l.text.as_str()).collect();
    assert_eq!(changed, ["two", "2", "four"]);
    assert!(diff.files[2].untracked);
    assert_eq!(diff.files[2].status, Status::Added);
    let shown = load(&folder, &args(&["--merge-base", "main"]), &HashSet::from(["Cargo.lock".to_string()]));
    assert_eq!((shown.files[0].fold.clone(), shown.files[0].added, shown.files[0].hunks.len()), (None, 1, 1));
}

#[test]
fn staged_and_two_commit_diffs_leave_untracked_files_out_and_pathspecs_narrow_both() {
    let folder = repo("staged");
    assert!(load(&folder, &args(&["--staged"]), &HashSet::new()).files.is_empty());
    assert_eq!(paths(&load(&folder, &args(&["main", "task"]), &HashSet::new())), ["a.txt"]);
    assert_eq!(paths(&load(&folder, &args(&["--", "b.txt"]), &HashSet::new())), ["b.txt"]);
    assert_eq!(paths(&load(&folder, &args(&[]), &HashSet::new())), ["Cargo.lock", "a.txt", "b.txt"]);
}

#[test]
fn gits_error_is_the_diff() {
    let folder = repo("error");
    let diff = load(&folder, &args(&["nope"]), &HashSet::new());
    assert!(diff.files.is_empty());
    assert!(diff.error.unwrap().contains("nope"));
    assert!(load("/", &args(&[]), &HashSet::new()).error.unwrap().contains("not a git repository"));
}

#[test]
fn ignored_paths_are_the_ones_git_ignores() {
    let folder = repo("ignored");
    assert_eq!(ignored(&args(&["target/out", "a.txt", "b.txt"]), &folder), HashSet::from(["target/out".to_string()]));
}

fn store(name: &str, files: usize) -> String {
    let folder = repo(name);
    let run = |args: &[&str]| {
        let mut all = vec!["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"];
        all.extend(args);
        git(&all, &folder, None).unwrap();
    };
    fs::create_dir_all(format!("{folder}/.pnpm-store/v3")).unwrap();
    for i in 0..files {
        fs::write(format!("{folder}/.pnpm-store/v3/f{i}.js"), format!("module.exports = {i};\n")).unwrap();
    }
    run(&["add", "."]);
    run(&["commit", "-qm", "store"]);
    folder
}

#[test]
fn a_diff_past_its_files_bound_is_a_list_naming_the_folder_that_holds_it() {
    let folder = store("bound-files", kanna_diff::MAX_FILES + 5);
    let diff = load(&folder, &args(&["--merge-base", "main"]), &HashSet::new());
    let bound = diff.bound.clone().expect("bounded");
    assert_eq!(bound.files, diff.files.len());
    assert_eq!(bound.folder.as_ref().map(|f| f.0.as_str()), Some(".pnpm-store"));
    assert!(bound.message().contains("showing the list; open a file to see its diff"), "{}", bound.message());
    assert!(bound.message().contains("a build folder or package store"), "{}", bound.message());
    assert!(diff.files.iter().all(|f| f.hunks.is_empty()));
    let store = diff.files.iter().find(|f| f.path == ".pnpm-store/v3/f7.js").unwrap();
    assert_eq!((store.fold.clone(), store.added, store.status), (Some(Fold::Listed), 1, Status::Added));
    let lock = diff.files.iter().find(|f| f.path == "Cargo.lock").unwrap();
    assert_eq!(lock.fold, Some(Fold::LockFile));
    let shown = load(&folder, &args(&["--merge-base", "main"]), &HashSet::from([".pnpm-store/v3/f7.js".to_string(), "b.txt".to_string()]));
    let file = |path: &str| shown.files.iter().find(|f| f.path == path).unwrap().clone();
    assert_eq!((file(".pnpm-store/v3/f7.js").fold, file(".pnpm-store/v3/f7.js").hunks[0].lines[0].text.clone()), (None, "module.exports = 7;".to_string()));
    assert_eq!((file("b.txt").fold, file("b.txt").hunks.len()), (None, 1));
    assert_eq!(file("a.txt").fold, Some(Fold::Listed));
}

#[test]
fn a_file_past_its_bytes_bound_shows_its_size_and_never_its_lines() {
    let folder = repo("bound-size");
    let line = "x".repeat(1023) + "\n";
    fs::write(format!("{folder}/big.min.js"), line.repeat(1100)).unwrap();
    fs::write(format!("{folder}/a.txt"), "one\n2\nthree\nfour\nfive\n").unwrap();
    let show = HashSet::from(["big.min.js".to_string()]);
    let diff = load(&folder, &args(&["--merge-base", "main"]), &show);
    assert!(diff.bound.is_none());
    let big = diff.files.iter().find(|f| f.path == "big.min.js").unwrap();
    assert_eq!((big.fold.clone(), big.size, big.hunks.len()), (Some(Fold::Size(1100 * 1024)), Some(1100 * 1024), 0));
    assert_eq!(big.fold.as_ref().unwrap().message("big.min.js"), "1.1 MiB: too big to show.");
    let a = diff.files.iter().find(|f| f.path == "a.txt").unwrap();
    assert_eq!((a.fold.clone(), a.added), (None, 3));
    assert!(!a.hunks.is_empty());
}

#[test]
fn a_diff_past_its_bytes_bound_is_a_list() {
    let folder = repo("bound-bytes");
    let line = "y".repeat(511) + "\n";
    for i in 0..10 {
        fs::write(format!("{folder}/part{i}.txt"), line.repeat(1000)).unwrap();
    }
    let diff = load(&folder, &args(&["--merge-base", "main"]), &HashSet::new());
    let bound = diff.bound.expect("bounded");
    assert!(bound.why.contains("of changes"), "{}", bound.why);
    assert!(bound.folder.is_none());
    assert!(diff.files.iter().all(|f| f.hunks.is_empty()));
}
