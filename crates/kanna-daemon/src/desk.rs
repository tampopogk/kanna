use crate::replica::{Hlc, Op, Peer, Record};
use crate::tasks::PROJECT;
use kanna_mux::TASKS_PER_PROJECT;
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub const LEFT: usize = 5;
pub const ALONE: &str = "local:";
pub const UPGRADE: &str = "upgrade";

pub type Away<'a> = &'a dyn Fn(&str) -> Option<Option<f64>>;

#[derive(Default)]
struct Project<'a> {
    desk: Vec<(&'a Record, Value)>,
    shelf: Vec<(&'a Record, Value)>,
    merging: Vec<(&'a Record, Value)>,
    left: Vec<(f64, Value)>,
}

pub fn picked(record: &Record) -> bool {
    record.get("desk")["on"] == true
}

pub fn on_desk(record: &Record) -> bool {
    picked(record) && record.text("queued").is_none() && record.text("state").is_some_and(|s| s != "done")
}

pub fn of_claim(claim: &Op) -> Value {
    match claim.value.as_str().is_some_and(|desk| !desk.is_empty()) {
        true => json!({ "on": true, "by": { "machine": claim.at.device, "who": UPGRADE } }),
        false => Value::Null,
    }
}

pub fn placed(record: &Record) -> bool {
    !record.get("desk").is_null()
}

pub fn asked(record: &Record) -> Option<&Hlc> {
    record.written("desk").filter(|_| placed(record) && record.get("desk")["by"]["who"] != UPGRADE)
}

pub fn unacted(record: &Record) -> Option<Hlc> {
    let stamp = asked(record)?;
    let acted = record.text("acted").and_then(Hlc::parse);
    acted.is_none_or(|acted| *stamp > acted).then(|| stamp.clone())
}

pub fn alone(machine: &str, clone: &str) -> String {
    format!("{ALONE}{machine}:{clone}")
}

pub fn key(record: &Record) -> Option<String> {
    let owner = record.text("owner").unwrap_or_default();
    match (record.text("clone"), record.text("project")) {
        (Some(clone), _) => Some(alone(owner, clone)),
        (None, project) => project.map(String::from),
    }
}

pub fn name_of(key: &str) -> String {
    key.rsplit('/').next().unwrap_or(key).to_string()
}

fn seconds(at: &Hlc) -> f64 {
    at.ms as f64 / 1000.0
}

pub fn view(records: &[&Record], peers: &[Peer], me: &Peer, away: Away) -> Vec<Value> {
    let named = |key: &str| std::iter::once(me).chain(peers).find(|p| p.key == key).map(|p| p.name.clone());
    let mut names: BTreeMap<&str, &str> = BTreeMap::new();
    let mut projects: BTreeMap<String, Project> = BTreeMap::new();
    for record in records {
        if let Some(project) = record.task.strip_prefix(PROJECT) {
            names.extend(record.text("name").map(|name| (project, name)));
            continue;
        }
        let (Some(state), Some(key)) = (record.text("state"), key(record)) else { continue };
        let project = projects.entry(key).or_default();
        let owner = record.text("owner").unwrap_or_default();
        if let Some((how, at)) = left(record, state, named(owner).is_some()) {
            let (machine, at) = match at {
                Some(at) => (named(&at.device).unwrap_or_else(|| at.device.chars().take(8).collect()), seconds(at)),
                None => (me.name.clone(), away(owner).flatten().unwrap_or(0.0)),
            };
            project.left.push((at, json!({ "id": record.task, "name": record.get("name"), "machine": machine, "how": how, "at": at })));
        }
        let Some(machine) = named(owner).filter(|_| state != "done") else { continue };
        let gone = if owner == me.key { None } else { away(owner) };
        let row = json!({
            "id": record.task,
            "name": record.get("name"),
            "message": record.text("message"),
            "machine": machine,
            "here": owner == me.key,
            "pane": null,
            "workspace": null,
            "born": seconds(&record.born()),
            "state": "stopped",
            "awaySince": gone.flatten(),
            "starts": on_desk(record) && unacted(record).is_some(),
            "why": record.text("why").filter(|_| on_desk(record)),
        });
        let list = match (record.text("queued"), picked(record)) {
            (Some(_), _) => &mut project.merging,
            (None, true) => &mut project.desk,
            (None, false) => &mut project.shelf,
        };
        list.push((record, row));
    }
    let rows = |mut list: Vec<(&Record, Value)>| -> Vec<Value> {
        list.sort_by(|(a, _), (b, _)| (a.born().ms, &a.task).cmp(&(b.born().ms, &b.task)));
        list.into_iter().map(|(_, row)| row).collect()
    };
    projects
        .into_iter()
        .map(|(key, project)| {
            let mut left = project.left;
            left.sort_by(|(a, _), (b, _)| b.total_cmp(a));
            left.truncate(LEFT);
            let desk = rows(project.desk);
            json!({
                "project": key,
                "folder": null,
                "name": names.get(key.as_str()).map_or_else(|| name_of(&key), |name| name.to_string()),
                "limit": TASKS_PER_PROJECT,
                "count": desk.len(),
                "desk": desk,
                "shelf": rows(project.shelf),
                "merging": rows(project.merging),
                "left": left.into_iter().map(|(_, left)| left).collect::<Vec<_>>(),
            })
        })
        .collect()
}

fn left<'a>(record: &'a Record, state: &str, mine: bool) -> Option<(&'static str, Option<&'a Hlc>)> {
    let desk = record.written("desk").filter(|_| placed(record))?;
    let queued = record.text("queued").is_some();
    match (state == "done", queued, picked(record)) {
        (true, true, _) => Some(("landed", record.written("state"))),
        (true, false, true) => Some(("done", record.written("state"))),
        (true, false, false) => None,
        (false, _, true) if !mine => Some(("removed", None)),
        _ if !mine => None,
        (false, true, _) => Some(("queued", record.written("queued"))),
        (false, false, false) if record.get("desk")["by"]["who"] == "queue" => Some(("queued", Some(desk))),
        (false, false, false) => Some(("shelved", Some(desk))),
        (false, false, true) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROJECT_KEY: &str = "url:github.com/x/y";

    fn hlc(ms: i64, device: &str) -> Hlc {
        Hlc { ms, n: 0, device: device.into() }
    }

    struct Rig {
        replica: crate::replica::Replica,
        clock: i64,
    }

    impl Rig {
        fn new() -> Rig {
            Rig { replica: crate::replica::Replica::empty(), clock: 1000 }
        }

        fn set(&mut self, device: &str, task: &str, born: i64, fields: &[(&str, Value)]) -> &mut Rig {
            for (field, value) in fields {
                self.clock += 1000;
                let op = Op { at: hlc(self.clock, device), task: task.into(), birth: hlc(born, "a").text(), field: field.to_string(), value: value.clone() };
                self.replica.applied(&[op]);
            }
            self
        }

        fn task(&mut self, owner: &str, task: &str, born: i64) -> &mut Rig {
            self.set(owner, task, born, &[("project", json!(PROJECT_KEY)), ("name", json!(task)), ("state", json!("started")), ("owner", json!(owner))])
        }

        fn desk(&mut self, device: &str, task: &str, born: i64, on: bool) -> &mut Rig {
            self.set(device, task, born, &[("desk", json!({ "on": on, "by": { "machine": device, "who": "user" } }))])
        }

        fn seen_by(&self, me: &str, away: Away) -> Vec<Value> {
            let all = [Peer { key: "a".into(), name: "mbp".into() }, Peer { key: "b".into(), name: "studio".into() }];
            let (mine, peers): (Vec<Peer>, Vec<Peer>) = all.into_iter().partition(|p| p.key == me);
            view(&self.replica.records().collect::<Vec<_>>(), &peers, &mine[0], away)
        }

        fn one(&self) -> Value {
            let seen = self.seen_by("a", &|_| None);
            assert_eq!(seen.len(), 1, "{seen:?}");
            seen[0].clone()
        }
    }

    fn ids(list: &Value) -> Vec<&str> {
        list.as_array().unwrap().iter().map(|r| r["id"].as_str().unwrap()).collect()
    }

    #[test]
    fn the_desk_and_the_shelf_are_the_same_on_every_machine_oldest_first_and_ties_go_by_id() {
        let mut rig = Rig::new();
        for (owner, task, born) in [("b", "task-3", 30), ("a", "task-9", 10), ("b", "task-2", 10), ("a", "task-7", 5), ("b", "task-8", 4)] {
            rig.task(owner, task, born);
        }
        rig.desk("a", "task-3", 30, true).desk("b", "task-9", 10, true).desk("a", "task-2", 10, true);
        let (a, b) = (rig.one(), rig.seen_by("b", &|_| None)[0].clone());
        assert_eq!(ids(&a["desk"]), ["task-2", "task-9", "task-3"]);
        assert_eq!(ids(&a["shelf"]), ["task-8", "task-7"]);
        assert_eq!((ids(&a["desk"]), ids(&a["shelf"])), (ids(&b["desk"]), ids(&b["shelf"])));
        assert_eq!((&a["count"], &a["limit"], &a["project"], &a["name"]), (&json!(3), &json!(3), &json!(PROJECT_KEY), &json!("y")));
        assert_eq!((&a["desk"][0]["machine"], &a["desk"][0]["here"], &b["desk"][0]["here"]), (&json!("studio"), &json!(false), &json!(true)));
    }

    #[test]
    fn a_task_carries_its_first_message_on_every_machine() {
        let mut rig = Rig::new();
        rig.task("b", "task-1", 1).set("b", "task-1", 1, &[("message", json!("Fix the needle"))]);
        for me in ["a", "b"] {
            assert_eq!(rig.seen_by(me, &|_| None)[0]["shelf"][0]["message"], "Fix the needle");
        }
    }

    #[test]
    fn done_and_queued_are_off_the_desk_whatever_a_later_pick_says() {
        let mut rig = Rig::new();
        rig.task("a", "task-1", 1).task("a", "task-2", 2);
        rig.set("a", "task-1", 1, &[("state", json!("done"))]).set("a", "task-2", 2, &[("queued", json!("queue-1"))]);
        rig.desk("b", "task-1", 1, true).desk("b", "task-2", 2, true);
        let seen = rig.one();
        assert_eq!((ids(&seen["desk"]), ids(&seen["shelf"]), ids(&seen["merging"])), (vec![], vec![], vec!["task-2"]));
        assert_eq!(seen["count"], 0);
    }

    #[test]
    fn a_change_is_the_later_one_whichever_machine_made_it() {
        let mut rig = Rig::new();
        rig.task("b", "task-1", 1).desk("a", "task-1", 1, true).desk("b", "task-1", 1, false);
        assert_eq!(ids(&rig.one()["shelf"]), ["task-1"]);
        rig.desk("a", "task-1", 1, true);
        assert_eq!(ids(&rig.one()["desk"]), ["task-1"]);
    }

    #[test]
    fn a_claim_is_a_place_on_the_desk_from_when_it_was_made_and_asks_nothing_of_its_machine() {
        let mut rig = Rig::new();
        rig.task("b", "task-1", 1).set("b", "task-1", 1, &[("claim", json!("studio"))]);
        rig.task("b", "task-2", 2).set("b", "task-2", 2, &[("claim", json!("studio")), ("claim", Value::Null)]);
        let seen = rig.one();
        assert_eq!((ids(&seen["desk"]), ids(&seen["shelf"]), &seen["left"]), (vec!["task-1"], vec!["task-2"], &json!([])));
        assert_eq!((&seen["count"], &seen["desk"][0]["starts"]), (&json!(1), &json!(false)));
        let claim = Op { at: hlc(rig.clock, "b"), task: "task-1".into(), birth: hlc(1, "a").text(), field: "claim".into(), value: json!("studio") };
        rig.desk("a", "task-1", 1, false);
        rig.replica.applied(&[claim]);
        assert_eq!(ids(&rig.one()["shelf"]), ["task-1", "task-2"], "a claim that arrives after a later change leaves it");
    }

    #[test]
    fn more_than_the_limit_all_stay_and_the_count_says_so() {
        let mut rig = Rig::new();
        for n in 1..=4 {
            let task = format!("task-{n}");
            rig.task("b", &task, n).desk("a", &task, n, true);
        }
        let seen = rig.one();
        assert_eq!((seen["desk"].as_array().unwrap().len(), &seen["count"], &seen["limit"]), (4, &json!(4), &json!(3)));
    }

    #[test]
    fn a_removed_machine_s_tasks_are_off_the_list_and_the_count_and_say_they_left() {
        let mut rig = Rig::new();
        rig.task("gone", "task-1", 1).task("gone", "task-2", 2).task("a", "task-3", 3).desk("a", "task-1", 1, true).desk("a", "task-3", 3, true);
        let seen = rig.seen_by("a", &|key| (key == "gone").then_some(Some(77.0)))[0].clone();
        assert_eq!((ids(&seen["desk"]), ids(&seen["shelf"]), &seen["count"]), (vec!["task-3"], vec![], &json!(1)));
        assert_eq!(seen["left"], json!([{ "id": "task-1", "name": "task-1", "machine": "mbp", "how": "removed", "at": 77.0 }]));
    }

    #[test]
    fn a_picked_task_waits_for_its_machine_until_that_has_acted_on_the_pick() {
        let mut rig = Rig::new();
        rig.task("b", "task-1", 1).desk("a", "task-1", 1, true);
        let away = |key: &str| (key == "b").then_some(Some(50.0));
        let row = rig.seen_by("a", &away)[0]["desk"][0].clone();
        assert_eq!((&row["starts"], &row["awaySince"], &row["why"]), (&json!(true), &json!(50.0), &Value::Null));
        let stamp = rig.replica.births("task-1")[0].written("desk").unwrap().text();
        rig.set("b", "task-1", 1, &[("acted", json!(stamp)), ("why", json!("its branch conflicts"))]);
        let row = rig.one()["desk"][0].clone();
        assert_eq!((&row["starts"], &row["awaySince"], &row["why"]), (&json!(false), &Value::Null, &json!("its branch conflicts")));
        rig.desk("a", "task-1", 1, false);
        let row = rig.one()["shelf"][0].clone();
        assert_eq!((&row["starts"], &row["why"]), (&json!(false), &Value::Null));
    }

    #[test]
    fn a_project_with_no_identity_or_two_clones_of_one_is_its_machine_s_alone_by_clone() {
        let mut rig = Rig::new();
        rig.task("a", "task-1", 1).set("a", "task-1", 1, &[("project", json!("commit:abc")), ("clone", json!("/r/one"))]);
        rig.task("a", "task-2", 2).set("a", "task-2", 2, &[("project", json!("commit:abc")), ("clone", json!("/r/two"))]);
        rig.task("b", "task-3", 3).set("b", "task-3", 3, &[("project", json!("commit:abc"))]);
        rig.task("b", "task-4", 4).set("b", "task-4", 4, &[("project", Value::Null), ("clone", json!("/r/one"))]);
        let seen = rig.seen_by("a", &|_| None);
        let shown: Vec<(&str, &str, Vec<&str>)> = seen.iter().map(|p| (p["project"].as_str().unwrap(), p["name"].as_str().unwrap(), ids(&p["shelf"]))).collect();
        assert_eq!(shown, [("commit:abc", "commit:abc", vec!["task-3"]), ("local:a:/r/one", "one", vec!["task-1"]), ("local:a:/r/two", "two", vec!["task-2"]), ("local:b:/r/one", "one", vec!["task-4"])]);
    }

    #[test]
    fn a_project_s_own_record_is_no_task_and_gives_its_name() {
        let mut rig = Rig::new();
        rig.set("a", &format!("{PROJECT}{PROJECT_KEY}"), 1, &[("name", json!("Kanna"))]).task("a", "task-1", 1);
        let seen = rig.one();
        assert_eq!((&seen["name"], ids(&seen["shelf"])), (&json!("Kanna"), vec!["task-1"]));
    }

    #[test]
    fn the_last_few_that_left_say_how_where_and_when_newest_first() {
        let mut rig = Rig::new();
        for n in 1..=7 {
            rig.task("a", &format!("task-{n}"), n).desk("a", &format!("task-{n}"), n, true);
        }
        rig.desk("b", "task-1", 1, false);
        rig.set("a", "task-2", 2, &[("state", json!("done"))]);
        rig.set("a", "task-3", 3, &[("desk", json!({ "on": false, "by": { "machine": "a", "who": "term-1" } })), ("queued", json!("queue-1"))]);
        rig.set("a", "task-4", 4, &[("queued", json!("queue-2")), ("state", json!("done"))]);
        rig.task("a", "task-8", 8);
        let seen = rig.one();
        let left: Vec<(&str, &str, &str)> = seen["left"].as_array().unwrap().iter().map(|l| (l["id"].as_str().unwrap(), l["how"].as_str().unwrap(), l["machine"].as_str().unwrap())).collect();
        assert_eq!(left, [("task-4", "landed", "mbp"), ("task-3", "queued", "mbp"), ("task-2", "done", "mbp"), ("task-1", "shelved", "studio")]);
        assert!(seen["left"][0]["at"].as_f64() > seen["left"][1]["at"].as_f64());
        for n in 5..=7 {
            rig.desk("b", &format!("task-{n}"), n, false);
        }
        assert_eq!(rig.one()["left"].as_array().unwrap().len(), LEFT);
    }
}
