use crate::error::KmuxError;
use crate::json::{num, opt, Map, Value};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PaneType {
    Term,
    Web,
    Ios,
    Md,
    Code,
    Diff,
    Log,
    Serial,
    Run,
}

impl PaneType {
    pub const ALL: [PaneType; 9] = [PaneType::Term, PaneType::Web, PaneType::Ios, PaneType::Md, PaneType::Code, PaneType::Diff, PaneType::Log, PaneType::Serial, PaneType::Run];

    pub fn as_str(self) -> &'static str {
        match self {
            PaneType::Term => "term",
            PaneType::Web => "web",
            PaneType::Ios => "ios",
            PaneType::Md => "md",
            PaneType::Code => "code",
            PaneType::Diff => "diff",
            PaneType::Log => "log",
            PaneType::Serial => "serial",
            PaneType::Run => "run",
        }
    }

    pub fn parse(name: &str) -> Option<PaneType> {
        PaneType::ALL.into_iter().find(|t| t.as_str() == name)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaneState {
    Starting,
    Running,
    Exited,
    Failed,
}

impl PaneState {
    pub fn as_str(self) -> &'static str {
        match self {
            PaneState::Starting => "starting",
            PaneState::Running => "running",
            PaneState::Exited => "exited",
            PaneState::Failed => "failed",
        }
    }

    pub fn parse(name: &str) -> Option<PaneState> {
        [PaneState::Starting, PaneState::Running, PaneState::Exited, PaneState::Failed].into_iter().find(|s| s.as_str() == name)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct History {
    pub back: Vec<Visit>,
    pub forward: Vec<Visit>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Visit {
    pub kind: PaneType,
    pub at: String,
}

impl History {
    pub fn record(&self, out: &mut Map) {
        if !self.back.is_empty() {
            out.insert("back".into(), Value::Bool(true));
        }
        if !self.forward.is_empty() {
            out.insert("forward".into(), Value::Bool(true));
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Comment {
    pub path: String,
    pub first: u64,
    pub last: u64,
    pub text: String,
}

impl Comment {
    pub fn to_json(&self) -> Value {
        let mut out = Map::new();
        out.insert("path".into(), Value::String(self.path.clone()));
        out.insert("first".into(), num(self.first as f64));
        out.insert("last".into(), num(self.last as f64));
        out.insert("text".into(), Value::String(self.text.clone()));
        Value::Object(out)
    }

    pub fn from_json(value: &Value) -> Option<Comment> {
        let line = |key: &str| value.get(key).and_then(Value::as_u64).filter(|l| *l > 0);
        let (first, last) = (line("first")?, line("last")?);
        Some(Comment {
            path: value.get("path")?.as_str()?.to_string(),
            first,
            last: last.max(first),
            text: value.get("text")?.as_str()?.to_string(),
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stop {
    pub path: String,
    pub first: u64,
    pub last: u64,
    pub text: String,
    pub doc: bool,
    pub thread: Option<String>,
}

impl Stop {
    pub fn to_json(&self) -> Value {
        let mut out = Map::new();
        out.insert("path".into(), Value::String(self.path.clone()));
        out.insert("first".into(), num(self.first as f64));
        out.insert("last".into(), num(self.last as f64));
        out.insert("text".into(), Value::String(self.text.clone()));
        if self.doc {
            out.insert("doc".into(), Value::Bool(true));
        }
        if let Some(thread) = &self.thread {
            out.insert("thread".into(), Value::String(thread.clone()));
        }
        Value::Object(out)
    }

    pub fn from_json(value: &Value) -> Option<Stop> {
        let comment = Comment::from_json(value)?;
        Some(Stop {
            path: comment.path,
            first: comment.first,
            last: comment.last,
            text: comment.text,
            doc: value.get("doc").and_then(Value::as_bool).unwrap_or(false),
            thread: value.get("thread").and_then(Value::as_str).map(String::from),
        })
    }

    pub fn comment(&self) -> Comment {
        Comment { path: self.path.clone(), first: self.first, last: self.last, text: self.text.clone() }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tour {
    pub stops: Vec<Stop>,
    pub at: usize,
}

impl Tour {
    pub fn to_json(&self) -> Value {
        let mut out = Map::new();
        out.insert("stops".into(), Value::Array(self.stops.iter().map(Stop::to_json).collect()));
        out.insert("at".into(), num(self.at as f64 + 1.0));
        Value::Object(out)
    }

    pub fn from_json(value: &Value) -> Option<Tour> {
        let stops: Vec<Stop> = value.get("stops")?.as_array()?.iter().filter_map(Stop::from_json).collect();
        let at = value.get("at").and_then(Value::as_u64).unwrap_or(1).max(1) as usize - 1;
        (!stops.is_empty()).then(|| Tour { at: at.min(stops.len() - 1), stops })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct StopMark {
    pub owner: String,
    pub at: usize,
    pub of: usize,
    pub thread: Option<String>,
}

impl StopMark {
    pub fn to_json(&self) -> Value {
        let mut out = Map::new();
        out.insert("owner".into(), Value::String(self.owner.clone()));
        out.insert("at".into(), num(self.at as f64 + 1.0));
        out.insert("of".into(), num(self.of as f64));
        if let Some(thread) = &self.thread {
            out.insert("thread".into(), Value::String(thread.clone()));
        }
        Value::Object(out)
    }

    pub fn from_json(value: &Value) -> Option<StopMark> {
        let at = value.get("at").and_then(Value::as_u64).filter(|a| *a > 0)? as usize - 1;
        let of = value.get("of").and_then(Value::as_u64)? as usize;
        Some(StopMark {
            owner: value.get("owner")?.as_str()?.to_string(),
            at,
            of: of.max(at + 1),
            thread: value.get("thread").and_then(Value::as_str).map(String::from),
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pane {
    pub id: String,
    pub name: Option<String>,
    pub kind: PaneType,
    pub state: PaneState,
    pub exit_code: Option<i64>,
    pub error: Option<String>,
    pub command: Option<String>,
    pub cwd: Option<String>,
    pub opened_in: Option<String>,
    pub url: Option<String>,
    pub title: Option<String>,
    pub app: Option<String>,
    pub device: Option<String>,
    pub path: Option<String>,
    pub line: Option<u64>,
    pub comment: Option<Comment>,
    pub tour: Option<Tour>,
    pub stop: Option<StopMark>,
    pub git_args: Option<Vec<String>>,
    pub view: Option<String>,
    pub agent: Option<String>,
    pub markup: bool,
    pub diff_base: Option<String>,
    pub baud: Option<u32>,
    pub line_ending: Option<String>,
    pub run: Option<String>,
    pub history: Option<History>,
    pub session: Option<String>,
    pub pid: Option<i64>,
    pub status: Option<String>,
    pub hung_up: bool,
    pub waits_on_you: bool,
    pub terminal: Option<String>,
}

impl Pane {
    pub fn new(id: &str, name: Option<String>, kind: PaneType) -> Pane {
        Pane {
            id: id.into(),
            name,
            kind,
            state: PaneState::Starting,
            exit_code: None,
            error: None,
            command: None,
            cwd: None,
            opened_in: None,
            url: None,
            title: None,
            app: None,
            device: None,
            path: None,
            line: None,
            comment: None,
            tour: None,
            stop: None,
            git_args: None,
            view: None,
            agent: None,
            markup: false,
            diff_base: None,
            baud: None,
            line_ending: None,
            run: None,
            history: None,
            session: None,
            pid: None,
            status: None,
            hung_up: false,
            waits_on_you: false,
            terminal: None,
        }
    }

    pub fn lost(&self) -> bool {
        self.kind == PaneType::Term && self.state == PaneState::Exited && self.exit_code.is_none() && !self.hung_up
    }

    pub fn status(&self) -> Option<&str> {
        match (self.kind, self.state) {
            (PaneType::Term, PaneState::Exited) if self.waits_on_you => Some("needs-you"),
            (PaneType::Term, _) if self.waits_on_you && self.status.as_deref() != Some("working") => Some("needs-you"),
            (PaneType::Term, PaneState::Exited) => Some("exited"),
            (PaneType::Term, _) => self.status.as_deref(),
            _ => None,
        }
    }

    pub fn program(&self) -> Option<String> {
        let words = shlex::split(self.command.as_deref()?)?;
        let first = match words.get(1).map(String::as_str) {
            Some("--codex-remote") => words.get(3)?,
            _ => words.first()?,
        };
        Some(first.rsplit('/').next().unwrap_or(first).to_string()).filter(|p| !p.is_empty())
    }

    pub fn label(&self) -> String {
        match &self.name {
            Some(name) => format!("{name} ({})", self.id),
            None => self.id.clone(),
        }
    }

    pub fn tab_name(&self) -> Option<String> {
        let name = match (&self.name, self.kind) {
            (Some(name), _) => Some(name.clone()),
            (None, PaneType::Md | PaneType::Code) => self.path.as_deref().and_then(file_name),
            (None, PaneType::Web) => self.title.clone().filter(|t| !t.trim().is_empty()).or_else(|| self.url.as_deref().and_then(host)),
            (None, PaneType::Diff | PaneType::Log) => Some(std::iter::once(self.kind.as_str()).chain(self.git_args.iter().flatten().map(String::as_str)).collect::<Vec<_>>().join(" ")),
            (None, PaneType::Serial) => self.title.clone().filter(|t| !t.trim().is_empty()).or_else(|| self.path.as_deref().and_then(file_name).map(|n| n.trim_start_matches("cu.").to_string())),
            (None, PaneType::Run) => Some("Run".into()),
            (None, PaneType::Term | PaneType::Ios) => None,
        };
        name.map(|n| n.chars().filter(|c| !c.is_control()).collect::<String>().trim().to_string()).filter(|n| !n.is_empty())
    }

    pub fn summary(&self) -> Value {
        let mut out = Map::new();
        out.insert("id".into(), Value::String(self.id.clone()));
        out.insert("name".into(), opt(self.name.as_deref()));
        out.insert("type".into(), self.kind.as_str().into());
        out.insert("state".into(), self.state.as_str().into());
        if let Some(history) = &self.history {
            history.record(&mut out);
        }
        match self.kind {
            PaneType::Term => {
                out.insert("terminal".into(), opt(self.terminal.as_deref()));
                out.insert("cmd".into(), opt(self.command.as_deref()));
                out.insert("cwd".into(), opt(self.cwd.as_deref()));
                if let Some(pid) = self.pid {
                    out.insert("pid".into(), num(pid as f64));
                }
            }
            PaneType::Web => {
                out.insert("url".into(), opt(self.url.as_deref()));
                out.insert("history".into(), Value::Bool(self.history.is_some()));
                if self.markup {
                    out.insert("markup".into(), Value::Bool(true));
                }
                if let Some(agent) = &self.agent {
                    out.insert("agent".into(), Value::String(agent.clone()));
                }
            }
            PaneType::Ios => {
                out.insert("app".into(), opt(self.app.as_deref()));
                out.insert("device".into(), opt(self.device.as_deref()));
            }
            PaneType::Md => {
                out.insert("path".into(), opt(self.path.as_deref()));
                out.insert("agent".into(), opt(self.agent.as_deref()));
                if self.markup {
                    out.insert("markup".into(), Value::Bool(true));
                }
                if let Some(base) = &self.diff_base {
                    out.insert("diff".into(), Value::String(base.clone()));
                }
            }
            PaneType::Code => {
                out.insert("path".into(), opt(self.path.as_deref()));
                if let Some(line) = self.line {
                    out.insert("line".into(), num(line as f64));
                }
                if let Some(comment) = &self.comment {
                    out.insert("comment".into(), comment.to_json());
                }
            }
            PaneType::Diff => {
                out.insert("path".into(), opt(self.path.as_deref()));
                out.insert("args".into(), diff_args(self.git_args.as_deref()));
                out.insert("view".into(), Value::String(self.view.clone().unwrap_or_else(|| "unified".into())));
            }
            PaneType::Log => {
                out.insert("path".into(), opt(self.path.as_deref()));
                out.insert("args".into(), diff_args(self.git_args.as_deref()));
            }
            PaneType::Serial => serial_fields(self, &mut out),
            PaneType::Run => {
                out.insert("run".into(), opt(self.run.as_deref()));
            }
        }
        if let Some(stop) = &self.stop {
            out.insert("tour".into(), stop.to_json());
        }
        if let Some(tour) = &self.tour {
            out.insert("tour".into(), Value::Object(Map::from_iter([("at".to_string(), num(tour.at as f64 + 1.0)), ("of".to_string(), num(tour.stops.len() as f64))])));
        }
        if let Some(code) = self.exit_code {
            out.insert("exitCode".into(), num(code as f64));
        }
        if let Some(status) = self.status() {
            out.insert("status".into(), Value::String(status.into()));
        }
        if let Some(error) = &self.error {
            out.insert("error".into(), Value::String(error.clone()));
        }
        Value::Object(out)
    }
}

fn file_name(path: &str) -> Option<String> {
    path.trim_end_matches('/').rsplit('/').next().filter(|n| !n.is_empty()).map(String::from)
}

fn host(url: &str) -> Option<String> {
    let Some((_, rest)) = url.split_once("://") else { return file_name(url) };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let authority = authority.rsplit('@').next().unwrap_or("");
    let host = match authority.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or(""),
        None => authority.split(':').next().unwrap_or(""),
    };
    if host.is_empty() { file_name(rest.split(['?', '#']).next().unwrap_or("")) } else { Some(host.into()) }
}

#[derive(Debug, Default)]
pub struct Panes {
    panes: HashMap<String, Pane>,
    order: Vec<String>,
    counter: usize,
    terminals: usize,
    ptys: usize,
    content: bool,
    numbers: HashMap<&'static str, usize>,
}

pub const CONTENT_PREFIXES: [&str; 8] = ["term", "file", "page", "ios", "diff", "log", "serial", "runview"];

pub fn content_prefix(kind: PaneType) -> &'static str {
    match kind {
        PaneType::Term => "term",
        PaneType::Md | PaneType::Code => "file",
        PaneType::Web => "page",
        PaneType::Ios => "ios",
        PaneType::Diff => "diff",
        PaneType::Log => "log",
        PaneType::Serial => "serial",
        PaneType::Run => "runview",
    }
}

fn content_number(id: &str) -> Option<(&'static str, usize)> {
    let (prefix, n) = id.split_once('-')?;
    let prefix = CONTENT_PREFIXES.into_iter().find(|p| *p == prefix)?;
    let n: usize = n.parse().ok()?;
    (n > 0 && format!("{prefix}-{n}") == id).then_some((prefix, n))
}

pub fn terminal_number(id: &str) -> Option<usize> {
    let n: usize = id.strip_prefix("term-")?.parse().ok()?;
    (n > 0 && n < 1_000_000_000 && format!("term-{n}") == id).then_some(n)
}

pub fn pty_number(id: &str) -> Option<usize> {
    let n: usize = id.strip_prefix("pty-")?.parse().ok()?;
    (n > 0 && n < 1_000_000_000 && format!("pty-{n}") == id).then_some(n)
}

impl Panes {
    pub fn get(&self, id: &str) -> Option<&Pane> {
        self.panes.get(id)
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut Pane> {
        self.panes.get_mut(id)
    }

    pub fn pane(&self, reference: &str) -> Option<&Pane> {
        self.panes.get(reference).or_else(|| self.iter().find(|p| p.name.as_deref() == Some(reference)))
    }

    pub fn need(&self, reference: Option<&str>) -> Result<&Pane, KmuxError> {
        let reference = reference.ok_or_else(|| KmuxError::new("bad_request", "missing pane"))?;
        self.pane(reference).ok_or_else(|| KmuxError::new("not_found", format!("no pane \"{reference}\"")))
    }

    pub fn display(&self, id: &str) -> String {
        self.panes.get(id).and_then(|p| p.name.clone()).unwrap_or_else(|| id.into())
    }

    pub fn iter(&self) -> impl Iterator<Item = &Pane> {
        self.order.iter().filter_map(|id| self.panes.get(id))
    }

    pub fn ids(&self) -> Vec<String> {
        self.order.clone()
    }

    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }

    pub fn use_content_ids(&mut self) {
        self.content = true;
    }

    pub fn content_ids(&self) -> bool {
        self.content
    }

    pub fn next_id(&self, kind: PaneType) -> String {
        match (self.content, kind) {
            (false, _) => format!("p{}", self.counter + 1),
            (true, PaneType::Term) => format!("term-{}", self.terminals + 1),
            (true, kind) => format!("{}-{}", content_prefix(kind), self.numbers.get(content_prefix(kind)).copied().unwrap_or(0) + 1),
        }
    }

    pub fn make(&mut self, kind: PaneType, name: Option<String>) -> &mut Pane {
        let id = self.next_id(kind);
        match (self.content, kind) {
            (false, _) => self.counter += 1,
            (true, PaneType::Term) => self.terminals += 1,
            (true, kind) => *self.numbers.entry(content_prefix(kind)).or_insert(0) += 1,
        }
        let pane = Pane::new(&id, name, kind);
        let id = pane.id.clone();
        self.order.push(id.clone());
        self.panes.entry(id).or_insert(pane)
    }

    pub fn forget(&mut self, id: &str) -> Option<Pane> {
        self.order.retain(|p| p != id);
        self.panes.remove(id)
    }

    pub fn counter(&self) -> usize {
        self.counter
    }

    pub fn terminals(&self) -> usize {
        self.terminals
    }

    pub fn ptys(&self) -> usize {
        self.ptys
    }

    pub fn numbers(&self) -> HashMap<String, usize> {
        self.numbers.iter().map(|(k, v)| (k.to_string(), *v)).collect()
    }

    pub fn new_terminal(&mut self, id: &str) -> Option<String> {
        let pane = self.panes.get_mut(id).filter(|p| p.kind == PaneType::Term)?;
        self.ptys += 1;
        let terminal = format!("pty-{}", self.ptys);
        pane.terminal = Some(terminal.clone());
        Some(terminal)
    }

    pub fn note_numbers(&mut self, numbers: &HashMap<String, usize>) {
        for (prefix, n) in numbers {
            if let Some(prefix) = ["file", "page", "ios", "diff", "log", "serial", "runview"].into_iter().find(|p| p == prefix) {
                let at = self.numbers.entry(prefix).or_insert(0);
                *at = (*at).max(*n);
            }
        }
    }

    pub fn install(&mut self, panes: Vec<Pane>, counter: usize, terminals: usize, ptys: usize) {
        for (prefix, n) in panes.iter().filter_map(|p| content_number(&p.id)) {
            match prefix {
                "term" => self.terminals = self.terminals.max(n),
                prefix => {
                    let at = self.numbers.entry(prefix).or_insert(0);
                    *at = (*at).max(n);
                }
            }
        }
        let used = panes.iter().filter_map(|p| p.terminal.as_deref().and_then(terminal_number)).max().unwrap_or(0);
        let running = panes.iter().filter_map(|p| p.terminal.as_deref().and_then(pty_number)).max().unwrap_or(0);
        self.order = panes.iter().map(|p| p.id.clone()).collect();
        self.panes = panes.into_iter().map(|p| (p.id.clone(), p)).collect();
        self.counter = self.counter.max(counter);
        self.terminals = self.terminals.max(terminals).max(used);
        self.ptys = self.ptys.max(ptys).max(running);
    }
}

#[cfg(test)]
mod run_tests {
    use super::*;

    #[test]
    fn a_pane_keeps_its_id_and_each_run_gets_a_terminal_of_its_own() {
        let mut panes = Panes::default();
        panes.use_content_ids();
        let id = panes.make(PaneType::Term, None).id.clone();
        assert_eq!(panes.new_terminal(&id).as_deref(), Some("pty-1"));
        assert_eq!(panes.new_terminal(&id).as_deref(), Some("pty-2"));
        assert_eq!((panes.get(&id).unwrap().id.as_str(), panes.get(&id).unwrap().terminal.as_deref()), ("term-1", Some("pty-2")));
        assert!(panes.pane("pty-2").is_none(), "a pty is no way to name a pane");
        assert_eq!(panes.make(PaneType::Term, None).id, "term-2", "panes count on their own");
    }
}

#[cfg(test)]
mod status_tests {
    use super::*;

    #[test]
    fn agent_terminals_list_their_status_and_every_exited_terminal_says_so() {
        let mut pane = Pane::new("p1", None, PaneType::Term);
        pane.state = PaneState::Running;
        assert!(pane.summary().get("status").is_none());
        pane.status = Some("working".into());
        assert_eq!(pane.summary()["status"], "working");
        pane.state = PaneState::Exited;
        assert_eq!(pane.summary()["status"], "exited");
        pane.status = None;
        assert_eq!(pane.summary()["status"], "exited");
        let mut web = Pane::new("p2", None, PaneType::Web);
        web.state = PaneState::Exited;
        assert!(web.summary().get("status").is_none());
    }

    #[test]
    fn a_terminal_waiting_on_you_says_needs_you_unless_it_s_working() {
        let mut pane = Pane::new("p1", None, PaneType::Term);
        pane.state = PaneState::Running;
        pane.status = Some("idle".into());
        pane.waits_on_you = true;
        assert_eq!(pane.status(), Some("needs-you"));
        pane.status = Some("working".into());
        assert_eq!(pane.status(), Some("working"));
        pane.state = PaneState::Exited;
        assert_eq!(pane.status(), Some("needs-you"));
        pane.waits_on_you = false;
        assert_eq!(pane.status(), Some("exited"));
    }
}

#[cfg(test)]
mod program_tests {
    use super::*;

    #[test]
    fn a_terminal_names_the_agent_it_runs_through_codexs_wrapper() {
        let mut pane = Pane::new("p1", None, PaneType::Term);
        assert_eq!(pane.program(), None);
        pane.command = Some("/opt/bin/claude --dangerously-skip-permissions 'hi'".into());
        assert_eq!(pane.program().as_deref(), Some("claude"));
        pane.command = Some("'/A/Kanna.app/Contents/Helpers/kanna' --codex-remote '/Users/me/Library/Application Support/kanna' /x/codex --yolo 'You'\\''re a task'\\''s agent'".into());
        assert_eq!(pane.program().as_deref(), Some("codex"));
    }
}

#[cfg(test)]
mod pid_tests {
    use super::*;

    #[test]
    fn a_terminal_lists_its_pid_once_it_has_one() {
        let mut pane = Pane::new("p1", None, PaneType::Term);
        assert!(pane.summary().get("pid").is_none());
        pane.pid = Some(4242);
        assert_eq!(pane.summary().get("pid").and_then(|v| v.as_f64()), Some(4242.0));
    }
}

#[cfg(test)]
mod tab_name_tests {
    use super::*;

    fn pane(kind: PaneType, name: Option<&str>) -> Pane {
        Pane::new("p1", name.map(String::from), kind)
    }

    #[test]
    fn a_pane_names_its_tab_by_its_name_then_its_file_or_page() {
        let mut code = pane(PaneType::Code, None);
        code.path = Some("/repo/crates/kanna-daemon/src/store.rs".into());
        assert_eq!(code.tab_name().as_deref(), Some("store.rs"));
        let mut md = pane(PaneType::Md, None);
        md.path = Some("docs/specs/presenting.md".into());
        assert_eq!(md.tab_name().as_deref(), Some("presenting.md"));
        let mut named = pane(PaneType::Code, Some("diff"));
        named.path = Some("/repo/a.rs".into());
        assert_eq!(named.tab_name().as_deref(), Some("diff"));
        assert_eq!(pane(PaneType::Term, None).tab_name(), None);
        assert_eq!(pane(PaneType::Term, Some("logs")).tab_name().as_deref(), Some("logs"));
        assert_eq!(pane(PaneType::Ios, None).tab_name(), None);
        let mut diff = pane(PaneType::Diff, None);
        assert_eq!(diff.tab_name().as_deref(), Some("diff"));
        diff.git_args = Some(vec!["--merge-base".into(), "main".into()]);
        assert_eq!(diff.tab_name().as_deref(), Some("diff --merge-base main"));
    }

    #[test]
    fn a_web_pane_is_its_page_title_or_its_host_until_the_title_loads() {
        let mut web = pane(PaneType::Web, None);
        web.url = Some("https://user@docs.rs:443/serde/latest?x=1".into());
        assert_eq!(web.tab_name().as_deref(), Some("docs.rs"));
        web.title = Some("serde - Rust".into());
        assert_eq!(web.tab_name().as_deref(), Some("serde - Rust"));
        web.title = Some("  ".into());
        assert_eq!(web.tab_name().as_deref(), Some("docs.rs"));
        web.title = Some("\u{1b}]0;owned\u{7}\u{1b}[2Jpage\n".into());
        assert_eq!(web.tab_name().as_deref(), Some("]0;owned[2Jpage"), "no control characters reach a terminal through kanna workspace list");
        web.title = None;
        web.url = Some("http://[::1]:5173/".into());
        assert_eq!(web.tab_name().as_deref(), Some("::1"));
        web.url = Some("file:///Users/me/mockups/tabs.html".into());
        assert_eq!(web.tab_name().as_deref(), Some("tabs.html"));
    }
}

pub fn diff_args(args: Option<&[String]>) -> Value {
    Value::Array(args.unwrap_or_default().iter().cloned().map(Value::String).collect())
}

pub fn read_diff_args(value: Option<&Value>) -> Result<Option<Vec<String>>, KmuxError> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| item.as_str().map(String::from).ok_or_else(|| KmuxError::new("bad_request", "args must be a list of strings")))
            .collect::<Result<Vec<_>, _>>()
            .map(Some),
        Some(_) => Err(KmuxError::new("bad_request", "args must be a list of strings")),
    }
}

pub fn read_view(value: Option<&Value>) -> Result<Option<String>, KmuxError> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(view)) if view == "unified" || view == "split" => Ok(Some(view.clone())),
        Some(_) => Err(KmuxError::new("bad_request", "view must be unified or split")),
    }
}

pub const LINE_ENDINGS: [&str; 3] = ["lf", "crlf", "cr"];

pub fn serial_fields(pane: &Pane, out: &mut Map) {
    out.insert("path".into(), opt(pane.path.as_deref()));
    out.insert("device".into(), opt(pane.device.as_deref()));
    out.insert("title".into(), opt(pane.title.as_deref()));
    out.insert("baud".into(), num(pane.baud.unwrap_or(115_200) as f64));
    out.insert("lineEnding".into(), Value::String(pane.line_ending.clone().unwrap_or_else(|| "lf".into())));
}

pub fn read_baud(value: Option<&Value>) -> Result<Option<u32>, KmuxError> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(value) => match value.as_f64() {
            Some(n) if n >= 50.0 && n <= 20_000_000.0 && n.fract() == 0.0 => Ok(Some(n as u32)),
            _ => Err(KmuxError::new("bad_request", "baud must be a whole number of bits a second, from 50 to 20000000")),
        },
    }
}

pub fn read_line_ending(value: Option<&Value>) -> Result<Option<String>, KmuxError> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(ending)) if LINE_ENDINGS.contains(&ending.as_str()) => Ok(Some(ending.clone())),
        Some(_) => Err(KmuxError::new("bad_request", "lineEnding must be lf, crlf or cr")),
    }
}
