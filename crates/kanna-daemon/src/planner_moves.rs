use crate::db::Db;
use kanna_mux::json::Value;
use rusqlite::{params, Connection, OptionalExtension};
use std::path::{Path, PathBuf};

pub const OUT: &str = "out";

pub const IN: &str = "in";

pub const WAITING: &str = "waiting";
pub const PACKING: &str = "packing";
pub const SENDING: &str = "sending";
pub const GIVEN: &str = "given";

pub const RECEIVING: &str = "receiving";
pub const HELD: &str = "held";
pub const INSTALLING: &str = "installing";
pub const STARTING: &str = "starting";
pub const STOPPING: &str = "stopping";

pub const DONE: &str = "done";
pub const FAILED: &str = "failed";

#[derive(Clone, Debug, PartialEq)]
pub struct Move {
    pub id: String,
    pub project: String,
    pub role: String,
    pub peer: String,
    pub state: String,
    pub doc: Value,
}

impl Move {
    pub fn text(&self, key: &str) -> &str {
        self.doc.get(key).and_then(Value::as_str).unwrap_or_default()
    }

    pub fn number(&self, key: &str) -> f64 {
        self.doc.get(key).and_then(Value::as_f64).unwrap_or(0.0)
    }

    pub fn at(&self, state: &str) -> Move {
        Move { state: state.into(), ..self.clone() }
    }

    pub fn with(mut self, key: &str, value: Value) -> Move {
        self.doc[key] = value;
        self
    }

    pub fn is(&self, role: &str, states: &[&str]) -> bool {
        self.role == role && states.contains(&self.state.as_str())
    }
}

pub fn valid_id(id: &str) -> bool {
    id.strip_prefix("planner-").is_some_and(|rest| !rest.is_empty() && rest.len() <= 40 && rest.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
}

pub fn package(state: &Path, role: &str, id: &str) -> PathBuf {
    state.join("transfers").join(role).join(format!("{id}.bin"))
}

pub fn holding(state: &Path, id: &str) -> PathBuf {
    state.join("planners").join("held").join(id)
}

pub fn aside(state: &Path, project: &str) -> PathBuf {
    let name: String = project.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    state.join("planners").join("aside").join(name)
}

pub fn save(conn: &Connection, moving: &Move) -> rusqlite::Result<()> {
    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
    conn.execute(
        "insert into planner_moves (id, project, role, peer, state, doc, at) values (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         on conflict (id) do update set state = excluded.state, doc = excluded.doc, at = excluded.at",
        params![moving.id, moving.project, moving.role, moving.peer, moving.state, moving.doc.to_string(), at],
    )
    .map(|_| ())
}

fn row(r: &rusqlite::Row) -> rusqlite::Result<Move> {
    let doc: String = r.get(5)?;
    Ok(Move { id: r.get(0)?, project: r.get(1)?, role: r.get(2)?, peer: r.get(3)?, state: r.get(4)?, doc: serde_json::from_str(&doc).unwrap_or(Value::Null) })
}

pub fn found(db: &Db, id: &str) -> Option<Move> {
    db.atomically(|conn| conn.query_row("select id, project, role, peer, state, doc from planner_moves where id = ?1", [id], row).optional()).ok().flatten()
}

pub fn under_way(db: &Db) -> Vec<Move> {
    db.atomically(|conn| {
        let mut statement = conn.prepare("select id, project, role, peer, state, doc from planner_moves where state not in ('done', 'failed') order by at")?;
        let rows = statement.query_map([], row)?;
        rows.collect()
    })
    .unwrap_or_default()
}
