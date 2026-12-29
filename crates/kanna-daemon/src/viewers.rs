use kanna_mux::json::{string, Value};
use std::collections::HashSet;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Default)]
pub struct Shown {
    workspaces: HashSet<String>,
    active: Option<Instant>,
}

impl Shown {
    pub fn showing(&mut self, args: &Value) {
        self.workspaces = args["workspaces"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect();
    }

    pub fn active(&mut self, args: &Value, now: Instant) {
        let ago = args["ago"].as_f64().and_then(|ago| Duration::try_from_secs_f64(ago.max(0.0)).ok());
        self.active = self.active.max(ago.and_then(|ago| now.checked_sub(ago)));
    }

    pub fn shows(&self, workspace: &str) -> bool {
        self.workspaces.contains(workspace)
    }

    pub fn used(&self, terminal: Option<Instant>) -> Option<Instant> {
        self.active.max(terminal)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    App(String),
    Task(String),
    Nowhere,
}

impl Place {
    pub fn of(workspace: &Value) -> Place {
        let place = &workspace["where"];
        match ["planner", "quiz", "queue"].iter().find_map(|key| string(place, key)) {
            Some(app) => Place::App(app.to_string()),
            None => string(workspace, "id").filter(|_| place == "desk" || place == "shelf").map_or(Place::Nowhere, |id| Place::Task(id.to_string())),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Viewer {
    pub conn: u64,
    pub here: bool,
    pub shows: bool,
    pub used: Option<Instant>,
}

pub fn last_used(viewers: &[Viewer]) -> Option<u64> {
    viewers.iter().max_by_key(|v| (v.shows, v.used, v.here, v.conn)).map(|v| v.conn)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kanna_mux::json::json;

    fn viewer(conn: u64, here: bool, shows: bool, ago: Option<u64>, now: Instant) -> Viewer {
        Viewer { conn, here, shows, used: ago.map(|ago| now - Duration::from_secs(ago)) }
    }

    #[test]
    fn the_last_used_of_those_showing_the_task_wins_whichever_machine_it_is_on() {
        let now = Instant::now();
        assert_eq!(last_used(&[viewer(1, true, true, Some(60), now), viewer(2, false, true, Some(5), now), viewer(3, false, false, Some(0), now)]), Some(2));
        assert_eq!(last_used(&[viewer(1, true, false, Some(1), now), viewer(2, false, true, None, now)]), Some(2), "the one that shows it, though it was never used");
    }

    #[test]
    fn with_none_showing_the_task_it_is_the_last_used_of_all() {
        let now = Instant::now();
        assert_eq!(last_used(&[viewer(1, true, false, Some(60), now), viewer(2, false, false, Some(5), now)]), Some(2));
        assert_eq!(last_used(&[viewer(1, true, false, Some(5), now), viewer(2, false, false, Some(60), now)]), Some(1));
        assert_eq!(last_used(&[viewer(1, true, false, None, now), viewer(2, false, false, Some(600), now)]), Some(2), "used long ago is still used");
    }

    #[test]
    fn with_none_used_it_is_this_machines_app_then_the_newest() {
        let now = Instant::now();
        assert_eq!(last_used(&[viewer(1, true, false, None, now), viewer(2, false, false, None, now)]), Some(1));
        assert_eq!(last_used(&[viewer(2, false, false, None, now), viewer(3, false, false, None, now)]), Some(3));
        assert_eq!(last_used(&[]), None);
    }

    #[test]
    fn use_is_kept_in_this_daemons_own_time() {
        let now = Instant::now() + Duration::from_secs(3600);
        let mut shown = Shown::default();
        assert_eq!(shown.used(None), None);
        shown.active(&json!({ "ago": 30 }), now);
        assert_eq!(shown.used(None), Some(now - Duration::from_secs(30)));
        shown.active(&json!({ "ago": 90.5 }), now);
        assert_eq!(shown.used(None), Some(now - Duration::from_secs(30)), "a late report takes nothing back");
        assert_eq!(shown.used(Some(now)), Some(now), "typing in a terminal is use too");
        for odd in [json!({}), json!({ "ago": "now" }), json!({ "ago": 1e300 })] {
            shown.active(&odd, now);
            assert_eq!(shown.used(None), Some(now - Duration::from_secs(30)));
        }
        shown.active(&json!({ "ago": -5 }), now);
        assert_eq!(shown.used(None), Some(now), "never in the future");
    }

    #[test]
    fn what_an_app_shows_is_what_it_said_last() {
        let mut shown = Shown::default();
        shown.showing(&json!({ "workspaces": ["ws-1", "ws-2"] }));
        assert!(shown.shows("ws-1") && shown.shows("ws-2") && !shown.shows("ws-3"));
        shown.showing(&json!({ "workspaces": ["ws-3"] }));
        assert!(!shown.shows("ws-1") && shown.shows("ws-3"));
        shown.showing(&json!({ "workspaces": [] }));
        assert!(!shown.shows("ws-3"));
    }

    #[test]
    fn a_planner_quiz_or_queue_workspace_is_its_own_apps() {
        for key in ["planner", "quiz", "queue"] {
            assert_eq!(Place::of(&json!({ "id": "ws-1", "where": { key: "studio" } })), Place::App("studio".into()));
        }
        assert_eq!(Place::of(&json!({ "id": "ws-1", "where": "desk" })), Place::Task("ws-1".into()));
        assert_eq!(Place::of(&json!({ "id": "ws-2", "where": "shelf" })), Place::Task("ws-2".into()));
        assert_eq!(Place::of(&json!({ "id": "ws-3" })), Place::Nowhere);
    }
}
