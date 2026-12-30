mod support;

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use support::machines::*;
use support::Daemon;

fn list(daemon: &Daemon) -> Value {
    ask(daemon, "tasks", json!({ "action": "list" }))
}

fn project(daemon: &Daemon) -> Value {
    let listed = list(daemon);
    let projects = listed["projects"].as_array().unwrap();
    assert_eq!(projects.len(), 1, "{listed}");
    projects[0].clone()
}

fn ids(rows: &Value) -> Vec<String> {
    rows.as_array().unwrap().iter().map(|r| r["id"].as_str().unwrap().to_string()).collect()
}

fn desk(daemon: &Daemon) -> Vec<String> {
    ids(&project(daemon)["desk"])
}

fn row(daemon: &Daemon, task: &str) -> Value {
    let project = project(daemon);
    ["desk", "shelf", "merging"].iter().flat_map(|list| project[list].as_array().unwrap().clone()).find(|r| r["id"] == task).unwrap_or(Value::Null)
}

fn pick(daemon: &Daemon, task: &str) -> Value {
    ask(daemon, "tasks", json!({ "action": "pick", "task": task }))
}

fn shelve(daemon: &Daemon, task: &str) -> Value {
    ask(daemon, "tasks", json!({ "action": "shelve", "task": task }))
}

fn picked(daemon: &Daemon, task: &str) -> Value {
    let reply = pick(daemon, task);
    assert_eq!(reply["ok"], true, "{reply}");
    reply
}

fn shelved(daemon: &Daemon, task: &str) -> Value {
    let reply = shelve(daemon, task);
    assert_eq!(reply["ok"], true, "{reply}");
    reply
}

fn events(daemon: &Daemon, task: &str, what: &str) -> usize {
    ask(daemon, "tasks", json!({ "action": "events", "task": task }))["events"].as_array().unwrap().iter().filter(|e| e["what"] == what).count()
}

fn runs(daemon: &Daemon, task: &str) -> bool {
    row(daemon, task)["live"]["running"] == true
}

fn stamp(daemon: &Daemon, task: &str) -> String {
    let db = rusqlite::Connection::open(daemon.dir.join("state/kanna.db")).unwrap();
    db.query_row("select max(printf('%020d %010d', ms, n)) from record_ops where task = ?1 and field = 'desk'", [task], |row| row.get(0)).unwrap()
}

fn desks_told(daemon: &Daemon) -> Arc<Mutex<Vec<String>>> {
    let mut stream = UnixStream::connect(daemon.socket()).unwrap();
    let lines = BufReader::new(stream.try_clone().unwrap()).lines();
    writeln!(stream, "{}", json!({ "id": 0, "cmd": "app.hello", "args": { "pid": std::process::id(), "protocol": kanna_build::PROTOCOL, "panes": [] } })).unwrap();
    let told = Arc::new(Mutex::new(vec![]));
    let heard = told.clone();
    std::thread::spawn(move || {
        let _open = stream;
        for line in lines.map_while(Result::ok) {
            let message: Value = serde_json::from_str(&line).unwrap();
            if let Some(projects) = message["args"]["projects"].as_array().filter(|_| message["cmd"] == "tasks") {
                *heard.lock().unwrap() = projects.iter().flat_map(|p| ids(&p["desk"])).collect();
            }
        }
    });
    told
}

fn saved_then_stopped(daemon: &mut Daemon) {
    std::thread::sleep(std::time::Duration::from_secs(2));
    daemon.stop();
}

fn restarted(daemon: &mut Daemon) {
    saved_then_stopped(daemon);
    daemon.restart();
}

struct Two {
    a: Daemon,
    b: Daemon,
    here: PathBuf,
    there: PathBuf,
}

fn two(make: fn(&str) -> Daemon) -> Two {
    let (a, b) = (make("mbp"), make("studio"));
    pair(&a, &b);
    let (here, there) = (clone(&a, 0), clone(&b, 0));
    Two { a, b, here, there }
}

impl Two {
    fn on_a(&self, name: &str) -> String {
        new_task(&self.a, &self.here, &[name, "work 600", "--agent", &agent(&self.a)])
    }

    fn on_b(&self, name: &str) -> String {
        new_task(&self.b, &self.there, &[name, "work 600", "--agent", &agent(&self.b)])
    }

    fn both_know(&self, tasks: &[&String]) {
        within(20, "both machines to know the tasks", || [&self.a, &self.b].iter().all(|d| tasks.iter().all(|t| record(d, t)["state"].is_string())));
    }

    fn agree(&self, what: &str, want: &[&String]) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(45);
        loop {
            let (a, b) = (desk(&self.a), desk(&self.b));
            if a == b && a.iter().collect::<Vec<_>>() == want {
                return;
            }
            assert!(std::time::Instant::now() < deadline, "timed out waiting for {what}: mbp {a:?}, studio {b:?}, want {want:?}");
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }
}

#[test]
fn both_machines_print_one_desk_and_a_pick_starts_the_task_on_its_own_machine() {
    let two = two(machine);
    let old = two.on_b("Oldest, on the studio");
    let mid = two.on_a("Middle, on the mbp");
    let rest = two.on_b("Stays on the Shelf");
    let new = two.on_b("Newest, on the studio");
    two.both_know(&[&old, &mid, &rest, &new]);

    let reply = picked(&two.a, &new);
    assert_eq!((&reply["task"], &reply["machine"], &reply["starts"]), (&json!(new), &json!("studio"), &json!(true)), "{reply}");
    assert_eq!(record(&two.a, &new)["desk"]["by"]["who"], "user");
    within(30, "the studio to start it", || runs(&two.b, &new) && runs(&two.a, &new));
    picked(&two.b, &old);
    within(20, "the studio's own pick to reach the mbp", || desk(&two.a).len() == 2);
    picked(&two.a, &mid);
    two.agree("one order, oldest first", &[&old, &mid, &new]);
    assert_eq!((record(&two.a, &rest)["state"].as_str(), runs(&two.b, &rest)), (Some("waiting"), false), "only what's picked starts");
    let seen = row(&two.a, &new);
    assert_eq!((&seen["here"], &seen["machine"], &seen["starts"], &seen["awaySince"], &seen["why"]), (&json!(false), &json!("studio"), &json!(false), &Value::Null, &Value::Null), "{seen}");
    assert!(seen["pane"].as_str().is_some_and(|p| p.starts_with("term-")) && seen["workspace"].is_string(), "{seen}");

    let print = |daemon: &Daemon, repo: &Path| daemon.kanna_in(repo, &["task", "list"]).ok();
    within(30, "the same list on both, live states too", || {
        let (one, other) = (print(&two.a, &two.here), print(&two.b, &two.there));
        one == other && one.matches("working").count() == 3
    });
    let text = print(&two.a, &two.here);
    assert!(text.starts_with("Desk · 3 of 3\n") && text.contains("\n\nShelf\n"), "{text}");
    assert_eq!((text.matches("on studio").count(), text.matches("on mbp").count()), (3, 1), "{text}");

    let short = &new[..9];
    let said = two.a.kanna(&["task", "shelve", short]).ok();
    assert!(said.starts_with(&format!("moved {short} to the Shelf, still running")), "{said}");
    two.agree("the shelve to reach both", &[&old, &mid]);
    within(20, "the studio to put its workspace on the Shelf", || list(&two.b)["shelf"].as_array().unwrap().iter().any(|t| t["id"] == new.as_str() && t["running"] == true));
    assert_eq!(events(&two.b, &new, "shelved"), 1);
    let left = project(&two.b)["left"][0].clone();
    assert_eq!((&left["id"], &left["machine"], &left["how"]), (&json!(new), &json!("mbp"), &json!("shelved")), "{left}");
    two.b.kanna(&["task", "shelve", short]).fails(1, "is on the Shelf");
}

#[test]
fn both_machines_say_how_long_an_agent_has_been_idle_by_the_clock_of_the_one_that_runs_it() {
    let two = two(machine);
    let task = new_task(&two.b, &two.there, &["Studio work", "work 1", "--agent", &agent(&two.b)]);
    two.both_know(&[&task]);
    picked(&two.a, &task);
    let resting = |daemon: &Daemon| row(daemon, &task)["live"]["idleSince"].clone();
    within(30, "the studio's agent to end its turn, and the mbp to hear it", || resting(&two.b).is_f64() && resting(&two.a) == resting(&two.b));
    let own = list(&two.b)["desk"][0]["idleSince"].clone();
    assert_eq!(resting(&two.a), own, "the time is the studio's own, not when the mbp heard");
    for (daemon, repo) in [(&two.a, &two.here), (&two.b, &two.there)] {
        let text = daemon.kanna_in(repo, &["task", "list"]).ok();
        assert!(text.lines().any(|l| l.contains("Studio work  idle") && l.contains("  idle <1m  on studio")), "{text}");
    }
}

#[test]
fn a_refused_pick_changes_no_record_agent_or_state() {
    let two = two(machine);
    let full: Vec<String> = ["One", "Two", "Three"].iter().map(|n| two.on_b(n)).collect();
    let extra = two.on_b("Runs on the Shelf");
    let blocked = new_task(&two.b, &two.there, &["Blocked", "work 1", "--agent", &agent(&two.b), "--after", &extra]);
    two.both_know(&[&full[0], &full[1], &full[2], &extra, &blocked]);
    two.b.kanna(&["task", "start", &extra]).ok();
    within(20, "the mbp to know it runs", || runs(&two.a, &extra));
    let refused = |daemon: &Daemon, args: Value, code: &str, task: &str| {
        let look = || (record(&two.a, task), record(&two.b, task), row(&two.b, task)["pane"].clone(), runs(&two.b, task), desk(&two.a));
        let before = look();
        let reply = ask(daemon, "tasks", args);
        assert_eq!(reply["error"]["code"], code, "{reply}");
        std::thread::sleep(std::time::Duration::from_millis(500));
        assert_eq!(look(), before, "a refused pick changes nothing");
    };
    refused(&two.a, json!({ "action": "pick", "task": blocked }), "blocked", &blocked);
    refused(&two.b, json!({ "action": "pick", "task": blocked }), "blocked", &blocked);
    for task in &full {
        picked(&two.a, task);
    }
    within(30, "three on the Desk, running", || full.iter().all(|t| runs(&two.b, t)) && desk(&two.b).len() == 3);
    within(20, "the mbp to have heard so", || full.iter().all(|t| record(&two.a, t)["acted"].is_string() && runs(&two.a, t)));
    for daemon in [&two.a, &two.b] {
        refused(daemon, json!({ "action": "pick", "task": extra }), "task_limit", &extra);
        refused(daemon, json!({ "action": "pick", "task": blocked, "room": full[0] }), "blocked", &full[0]);
    }
    let made_room = ask(&two.a, "tasks", json!({ "action": "pick", "task": extra, "room": full[1] }));
    assert_eq!(made_room["ok"], true, "{made_room}");
    two.agree("the room made in the same write", &[&full[0], &full[2], &extra]);
    within(20, "the studio to shelve the other, still running", || list(&two.b)["shelf"].as_array().unwrap().iter().any(|t| t["id"] == full[1].as_str() && t["running"] == true));

    two.b.kanna(&["task", "done", &full[0], "--keep"]).ok();
    within(20, "a done task to leave both", || desk(&two.a).len() == 2 && desk(&two.b).len() == 2);
    within(20, "both to know whether it merged", || [&two.a, &two.b].iter().all(|d| record(d, &full[0])["merged"].is_object()));
    refused(&two.a, json!({ "action": "pick", "task": full[0] }), "done", &full[0]);
}

#[test]
fn edits_made_apart_join_and_going_over_the_limit_moves_nothing_off() {
    let mut two = two(machine);
    let (a1, a2, a3) = (two.on_a("A1"), two.on_a("A2"), two.on_a("A3"));
    let (b1, b2, b3) = (two.on_b("B1"), two.on_b("B2"), two.on_b("B3"));
    two.both_know(&[&a1, &a2, &a3, &b1, &b2, &b3]);
    picked(&two.a, &a3);
    within(30, "the studio to have A3 on the Desk", || desk(&two.b) == [a3.clone()] && runs(&two.b, &a3));

    saved_then_stopped(&mut two.b);
    picked(&two.a, &a1);
    picked(&two.a, &b1);
    shelved(&two.a, &a3);
    saved_then_stopped(&mut two.a);
    two.b.restart();
    shelved(&two.b, &a3);
    picked(&two.b, &a3);
    picked(&two.b, &b2);
    two.b.kanna(&["task", "done", &b1, "--keep"]).ok();
    two.a.restart();
    two.agree("different tasks both count, the later change to one task wins, and done is off", &[&a1, &a3, &b2]);
    within(30, "each to run on its own machine", || runs(&two.a, &a3) && runs(&two.a, &a1) && runs(&two.a, &b2));

    shelved(&two.a, &a3);
    two.agree("one off", &[&a1, &b2]);
    saved_then_stopped(&mut two.b);
    picked(&two.a, &a2);
    saved_then_stopped(&mut two.a);
    two.b.restart();
    picked(&two.b, &b3);
    two.a.restart();
    two.agree("four of three, all of them kept", &[&a1, &a2, &b2, &b3]);
    assert_eq!((project(&two.a)["count"].clone(), project(&two.a)["limit"].clone()), (json!(4), json!(3)));
    assert_eq!(pick(&two.b, &a3)["error"]["code"], "task_limit");
    assert_eq!(ask(&two.b, "tasks", json!({ "action": "pick", "task": a3, "room": b3 }))["error"]["code"], "task_limit", "room for one isn't enough");
    within(30, "both to run them", || [&a1, &a2, &b2, &b3].iter().all(|t| runs(&two.a, t) && runs(&two.b, t)));
}

#[test]
fn a_search_finds_another_machines_task_by_its_first_message_while_that_is_there_and_away() {
    let mut two = two(machine);
    let make = |name: &str, message: &str| new_task(&two.b, &two.there, &[name, message, "--agent", &agent(&two.b)]);
    let (on, off) = (make("On the Desk", "work 600 uniqueneedle"), make("On the Shelf", "work 600 uniqueneedle"));
    let other = make("Another", "work 600");
    two.both_know(&[&on, &off, &other]);
    picked(&two.a, &on);
    let finds = |daemon: &Daemon, repo: &Path| {
        let text = daemon.kanna_in(repo, &["task", "list", "UNIQUEneedle"]).ok();
        assert!(text.contains("On the Desk") && text.contains("On the Shelf") && !text.contains("Another"), "{text}");
    };
    within(30, "the studio to start it", || runs(&two.a, &on));
    finds(&two.b, &two.there);
    finds(&two.a, &two.here);

    saved_then_stopped(&mut two.b);
    within(60, "the mbp to see the studio is away", || row(&two.a, &on)["awaySince"].is_number());
    finds(&two.a, &two.here);
}

#[test]
fn a_pick_and_a_shelve_made_while_its_machine_is_away_are_each_acted_on_once() {
    let mut two = two(machine);
    let (task, off) = (two.on_b("Picked while away"), two.on_b("Shelved while away"));
    two.both_know(&[&task, &off]);
    picked(&two.a, &off);
    within(30, "the mbp to know it works", || row(&two.a, &off)["state"] == "working");

    saved_then_stopped(&mut two.b);
    within(60, "the mbp to see the studio is away", || row(&two.a, &off)["awaySince"].is_number());
    assert_eq!(row(&two.a, &off)["state"], "working", "its last known state");
    let reply = picked(&two.a, &task);
    assert_eq!((&reply["starts"], &reply["away"]), (&json!(true), &json!(true)), "{reply}");
    assert_eq!(row(&two.a, &task)["starts"], true);
    shelved(&two.a, &off);
    assert_eq!(desk(&two.a), [task.clone()]);
    restarted(&mut two.a);
    assert_eq!((desk(&two.a), row(&two.a, &task)["starts"].clone()), (vec![task.clone()], json!(true)), "kept across a restart");
    assert_eq!(row(&two.a, &off)["state"], "working");

    two.b.restart();
    within(30, "the studio to act on both", || runs(&two.b, &task) && desk(&two.b) == [task.clone()] && row(&two.a, &task)["starts"] == false);
    within(20, "the studio to shelve the other", || events(&two.b, &off, "shelved") == 1);
    assert!(runs(&two.b, &off), "shelving leaves it running");
    assert_eq!(events(&two.b, &task, "picked"), 1);

    two.b.kanna(&["task", "stop", &task]).ok();
    two.b.kanna(&["task", "stop", &off]).ok();
    within(20, "both to stop", || !runs(&two.b, &task) && !runs(&two.b, &off));
    restarted(&mut two.b);
    restarted(&mut two.a);
    within(30, "them to sync again", || row(&two.a, &task)["awaySince"].is_null() && row(&two.b, &task)["awaySince"].is_null());
    std::thread::sleep(std::time::Duration::from_secs(4));
    assert!(!runs(&two.b, &task) && !runs(&two.b, &off), "neither change is acted on again");
    assert_eq!((events(&two.b, &task, "picked"), events(&two.b, &off, "shelved")), (1, 1));
    assert_eq!(desk(&two.b), [task]);
}

#[test]
fn a_start_that_fails_leaves_the_task_on_the_desk_stopped_and_says_why() {
    let mut two = two(machine);
    let task = two.on_b("Can't start");
    two.both_know(&[&task]);
    let taken = two.there.join(".kanna-worktrees").join(&task);
    std::fs::create_dir_all(taken.parent().unwrap()).unwrap();
    std::fs::write(&taken, "in the way").unwrap();
    picked(&two.a, &task);
    within(30, "both to say why", || [&two.a, &two.b].iter().all(|d| row(d, &task)["why"].as_str().is_some_and(|why| why.contains("worktree"))));
    let seen = row(&two.a, &task);
    assert_eq!((&seen["state"], &seen["starts"], desk(&two.a), desk(&two.b)), (&json!("stopped"), &json!(false), vec![task.clone()], vec![task.clone()]), "{seen}");
    assert!(two.a.kanna_in(&two.here, &["task", "list"]).ok().contains("didn't start: "));
    set_runners(&two.there, 1);
    restarted(&mut two.b);
    std::thread::sleep(std::time::Duration::from_secs(4));
    assert_eq!((desk(&two.b), runs(&two.b, &task)), (vec![task.clone()], false), "still there after a restart, and no runner takes it");
    std::fs::remove_file(&taken).unwrap();
    two.b.kanna(&["task", "start", &task]).ok();
    within(30, "it to run, on the Desk", || runs(&two.a, &task) && desk(&two.a) == [task.clone()] && row(&two.a, &task)["why"].is_null());
}

#[test]
fn a_task_that_failed_to_start_elsewhere_starts_when_picked_again_from_here() {
    let two = two(machine);
    let task = two.on_b("Try again");
    two.both_know(&[&task]);
    let taken = two.there.join(".kanna-worktrees").join(&task);
    std::fs::create_dir_all(taken.parent().unwrap()).unwrap();
    std::fs::write(&taken, "in the way").unwrap();
    picked(&two.a, &task);
    within(30, "the mbp to know why it didn't start", || row(&two.a, &task)["why"].is_string() && row(&two.a, &task)["starts"] == false);
    std::fs::remove_file(&taken).unwrap();
    let reply = picked(&two.a, &task);
    assert_eq!((&reply["starts"], &reply["away"]), (&json!(true), &json!(false)), "{reply}");
    within(30, "it to run, on the Desk", || runs(&two.a, &task) && row(&two.a, &task)["starts"] == false && row(&two.a, &task)["why"].is_null());
    assert_eq!((desk(&two.a), desk(&two.b), events(&two.b, &task, "started")), (vec![task.clone()], vec![task.clone()], 1));

    let before = stamp(&two.a, &task);
    assert_eq!(picked(&two.a, &task)["starts"], false);
    assert_eq!(stamp(&two.a, &task), before, "a pick of a task that runs changes nothing");
}

#[test]
fn a_stopped_task_on_the_desk_starts_when_picked_again_from_either_machine() {
    let two = two(machine);
    let task = two.on_a("Stopped");
    two.both_know(&[&task]);
    picked(&two.a, &task);
    two.agree("it on both Desks", &[&task]);
    within(30, "it to run", || runs(&two.a, &task) && runs(&two.b, &task));
    for (from, starts) in [(&two.a, false), (&two.b, true)] {
        let before = events(&two.a, &task, "started");
        two.a.kanna(&["task", "stop", &task]).ok();
        within(30, "both to see it stopped", || !runs(&two.a, &task) && !runs(&two.b, &task));
        assert_eq!((desk(&two.a), desk(&two.b)), (vec![task.clone()], vec![task.clone()]));
        let reply = picked(from, &task);
        assert_eq!((&reply["starts"], &reply["why"]), (&json!(starts), &Value::Null), "{reply}");
        within(30, "it to run again", || runs(&two.a, &task) && runs(&two.b, &task));
        assert_eq!((desk(&two.a), desk(&two.b), events(&two.a, &task, "started")), (vec![task.clone()], vec![task.clone()], before + 1));
    }

    let before = stamp(&two.a, &task);
    picked(&two.a, &task);
    assert_eq!(stamp(&two.a, &task), before, "a pick of a task that runs changes nothing");
}

#[test]
fn a_picked_task_whose_machine_stays_away_starts_here_only_where_on_allows() {
    let mut two = two(quick);
    let task = two.on_b("Anywhere");
    let bound = new_task(&two.b, &two.there, &["Only there", "work 600", "--agent", &agent(&two.b), "--on", "studio"]);
    let left = two.on_b("Not picked");
    agent(&two.a);
    two.both_know(&[&task, &bound, &left]);
    saved_then_stopped(&mut two.b);
    picked(&two.a, &bound);
    picked(&two.a, &task);
    within(40, "the mbp to take it over", || record(&two.a, &task)["owner"] == key(&two.a).as_str() && row(&two.a, &task)["here"] == true);
    assert_eq!((record(&two.a, &bound)["state"].as_str(), row(&two.a, &bound)["starts"].clone()), (Some("waiting"), json!(true)));
    assert_eq!(row(&two.a, &left)["here"], false, "with no runners, one that wasn't picked waits");
    two.b.restart();
    within(30, "the studio to give it up and start its own", || row(&two.b, &task)["machine"] == "mbp" && runs(&two.b, &bound));
    two.agree("one Desk again", &[&task, &bound]);
}

#[test]
fn a_removed_machines_tasks_leave_the_desk() {
    let two = two(machine);
    let (mine, theirs) = (two.on_a("Mine"), two.on_b("Theirs"));
    two.both_know(&[&mine, &theirs]);
    picked(&two.a, &mine);
    picked(&two.a, &theirs);
    two.agree("both on the Desk", &[&mine, &theirs]);
    let told = desks_told(&two.a);
    within(30, "both agents to work", || [&mine, &theirs].iter().all(|t| row(&two.a, t)["state"] == "working"));
    within(10, "the app to be told of both", || *told.lock().unwrap() == [mine.clone(), theirs.clone()]);
    std::thread::sleep(std::time::Duration::from_secs(4));
    two.a.kanna(&["machine", "revoke", "studio"]).ok();
    within(10, "the app to be told that its task left", || *told.lock().unwrap() == [mine.clone()]);
    within(10, "its task to leave", || desk(&two.a) == [mine.clone()]);
    let left = project(&two.a)["left"][0].clone();
    assert_eq!((&left["id"], &left["how"]), (&json!(theirs), &json!("removed")), "{left}");
    assert!(left["at"].as_f64().unwrap() > 0.0, "{left}");
}

#[test]
fn a_removed_machines_picked_task_isn_t_taken_over() {
    let mut two = two(quick);
    let (picked_one, left) = (two.on_b("Picked"), two.on_b("Not picked"));
    agent(&two.a);
    two.both_know(&[&picked_one, &left]);
    saved_then_stopped(&mut two.b);
    picked(&two.a, &picked_one);
    within(60, "the mbp to see the studio is away", || row(&two.a, &picked_one)["awaySince"].is_number());
    two.a.kanna(&["machine", "revoke", "studio"]).ok();
    set_runners(&two.here, 2);
    std::thread::sleep(std::time::Duration::from_secs(9));
    for task in [&picked_one, &left] {
        assert_ne!(record(&two.a, task)["owner"], key(&two.a).as_str(), "{}", record(&two.a, task));
        assert!(!holds(&two.a, task));
    }
    assert!(desk(&two.a).is_empty());
}

fn back_to_claims(daemon: &Daemon, name: &str) {
    let db = rusqlite::Connection::open(daemon.dir.join("state/kanna.db")).unwrap();
    db.execute("update record_ops set field = 'claim', value = ?1 where field = 'desk'", [json!(name).to_string()]).unwrap();
    db.execute("delete from record_ops where field = 'acted'", []).unwrap();
    db.execute("update tasks set doc = json_remove(doc, '$.acted')", []).unwrap();
}

#[test]
fn two_full_desks_of_claims_join_as_six_of_three_and_nothing_moves() {
    let (mut a, mut b) = (machine("mbp"), machine("studio"));
    let (here, there) = (clone(&a, 0), clone(&b, 0));
    let three = |daemon: &Daemon, repo: &Path| -> Vec<String> {
        let tasks: Vec<String> = ["One", "Two", "Three"].iter().map(|n| new_task(daemon, repo, &[n, "work 600", "--agent", &agent(daemon)])).collect();
        tasks.iter().for_each(|t| {
            picked(daemon, t);
        });
        tasks
    };
    let (mine, theirs) = (three(&a, &here), three(&b, &there));
    let shelf = new_task(&a, &here, &["On the Shelf", "work 1", "--agent", &agent(&a)]);
    let panes = |daemon: &Daemon, tasks: &[String]| tasks.iter().map(|t| row(daemon, t)["pane"].clone()).collect::<Vec<_>>();
    let before = (panes(&a, &mine), panes(&b, &theirs));
    saved_then_stopped(&mut a);
    saved_then_stopped(&mut b);
    back_to_claims(&a, "mbp");
    back_to_claims(&b, "studio");
    a.restart();
    b.restart();
    assert_eq!((desk(&a), desk(&b)), (mine.clone(), theirs.clone()));
    let upgraded = record(&a, &mine[0])["desk"].clone();
    assert_eq!((&upgraded["on"], &upgraded["by"]["who"]), (&json!(true), &json!("upgrade")), "{upgraded}");
    assert_eq!(record(&a, &shelf)["desk"], Value::Null);
    pair(&a, &b);
    let all: Vec<&String> = mine.iter().chain(&theirs).collect();
    within(30, "one Desk of six", || desk(&a) == desk(&b) && desk(&a).iter().collect::<Vec<_>>() == all);
    let text = a.kanna_in(&here, &["task", "list"]).ok();
    assert!(text.starts_with("Desk · 6 of 3\n"), "{text}");
    assert_eq!((panes(&a, &mine), panes(&b, &theirs)), before);
    assert!(mine.iter().all(|t| events(&a, t, "shelved") == 0 && events(&a, t, "picked") == 1 && runs(&a, t)));
    assert_eq!(pick(&a, &shelf)["error"]["code"], "task_limit");

    shelved(&a, &mine[0]);
    restarted(&mut a);
    within(20, "the upgrade happens once", || !desk(&a).contains(&mine[0]) && !desk(&b).contains(&mine[0]));
}

#[test]
fn an_upgrade_with_a_machine_away_keeps_its_claims_and_a_shelve_made_meanwhile() {
    let mut two = two(machine);
    let (kept, off) = (two.on_b("Stays on the Desk"), two.on_b("Shelved while away"));
    two.both_know(&[&kept, &off]);
    picked(&two.b, &kept);
    picked(&two.b, &off);
    within(30, "the mbp to know both work", || runs(&two.a, &kept) && runs(&two.a, &off));
    two.agree("both on the Desk", &[&kept, &off]);
    saved_then_stopped(&mut two.a);
    saved_then_stopped(&mut two.b);
    back_to_claims(&two.a, "studio");
    back_to_claims(&two.b, "studio");

    two.a.restart();
    let before = project(&two.a);
    assert_eq!((ids(&before["desk"]), &before["count"]), (vec![kept.clone(), off.clone()], &json!(2)), "{before}");
    assert!([&kept, &off].iter().all(|t| row(&two.a, t)["starts"] == false), "nothing is asked of the studio");
    shelved(&two.a, &off);
    two.b.restart();
    within(30, "the studio to shelve it", || events(&two.b, &off, "shelved") == 1);
    two.agree("the shelve to hold on both", &[&kept]);
    assert!(runs(&two.b, &kept) && runs(&two.b, &off));
    assert_eq!((events(&two.b, &kept, "picked"), events(&two.b, &kept, "shelved")), (1, 0));
}

#[test]
fn two_local_clones_with_one_first_commit_stay_two_projects() {
    let a = machine("mbp");
    let folder = a.dir.join("home/.kanna-v4/repos/local");
    let one = folder.join("one");
    std::fs::create_dir_all(&one).unwrap();
    git(&one, &["init", "-q", "-b", "main"]);
    git(&one, &["commit", "-q", "--allow-empty", "-m", "first"]);
    git(&folder, &["clone", "-q", "one", "two"]);
    let two = folder.join("two");
    git(&two, &["remote", "remove", "origin"]);
    let (one, two) = (one.canonicalize().unwrap(), two.canonicalize().unwrap());
    set_runners(&one, 0);
    let codex = agent(&a);
    let made: Vec<String> = ["1", "2", "3", "4"].iter().map(|n| new_task(&a, &one, &[n, "work 600", "--agent", &codex])).collect();
    let other = new_task(&a, &two, &["other", "work 600", "--agent", &codex]);
    let projects = || list(&a)["projects"].as_array().unwrap().clone();
    within(20, "two projects", || projects().len() == 2);
    for task in &made[..3] {
        picked(&a, task);
    }
    assert_eq!(pick(&a, &made[3])["error"]["code"], "task_limit");
    picked(&a, &other);
    let mut found: Vec<(Value, usize)> = projects().iter().map(|p| (p["folder"].clone(), p["desk"].as_array().unwrap().len())).collect();
    found.sort_by_key(|(folder, _)| folder.to_string());
    assert_eq!(found, [(json!(one), 3), (json!(two), 1)]);
    let mut names: Vec<Value> = projects().iter().map(|p| p["name"].clone()).collect();
    names.sort_by_key(Value::to_string);
    assert_eq!(names, ["one", "two"], "a project with no origin is named for its folder");
    let text = a.kanna_in(&two, &["task", "list"]).ok();
    assert!(text.starts_with("Desk · 1 of 3\n") && !text.contains("on mbp"), "one machine isn't named: {text}");
}
