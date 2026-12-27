use crate::json::{json, Value};
use crate::model::Dock;
use crate::tabs::Tabs;

pub const MAC_APP: &str = "mac";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Where {
    Desk(String),
    Shelf,
    Planner(String),
    Quiz(String),
    Queue(String),
}

impl Where {
    pub fn to_json(&self) -> Value {
        match self {
            Where::Desk(app) => json!({ "desk": app }),
            Where::Shelf => "shelf".into(),
            Where::Planner(app) => json!({ "planner": app }),
            Where::Quiz(app) => json!({ "quiz": app }),
            Where::Queue(app) => json!({ "queue": app }),
        }
    }

    pub fn read(value: Option<&Value>) -> Option<Where> {
        match value? {
            Value::String(place) if place == "shelf" => Some(Where::Shelf),
            Value::Object(place) => {
                let app = |key: &str| place.get(key).and_then(Value::as_str).map(String::from);
                app("desk").map(Where::Desk).or_else(|| app("planner").map(Where::Planner)).or_else(|| app("quiz").map(Where::Quiz)).or_else(|| app("queue").map(Where::Queue))
            }
            _ => None,
        }
    }

    pub fn upgrade(value: &Value) -> Value {
        match value {
            Value::String(place) if place == "shelf" => json!({ "desk": MAC_APP }),
            Value::String(place) if place == "backlog" => "shelf".into(),
            Value::Object(place) if place.contains_key("shelf") => json!({ "desk": place.get("shelf").cloned().unwrap_or(Value::Null) }),
            Value::Object(place) if place.contains_key("desk") => json!({ "desk": MAC_APP }),
            _ => value.clone(),
        }
    }

    pub fn app(&self) -> Option<&str> {
        match self {
            Where::Desk(app) | Where::Planner(app) | Where::Quiz(app) | Where::Queue(app) => Some(app),
            Where::Shelf => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Workspace {
    pub id: String,
    pub dock: Dock,
    pub tabs: Tabs,
    pub place: Where,
    pub left_at: Option<f64>,
    pub background: Vec<String>,
}

impl Workspace {
    pub(crate) fn new(id: String, dock: Dock, place: Where) -> Workspace {
        Workspace { id, dock, tabs: Tabs::default(), place, left_at: None, background: vec![] }
    }

    pub fn is_task(&self) -> bool {
        !matches!(self.place, Where::Planner(_) | Where::Quiz(_) | Where::Queue(_))
    }

    pub fn summary(&self) -> Value {
        json!({ "id": self.id, "where": self.place.to_json() })
    }
}
