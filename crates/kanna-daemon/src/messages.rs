use kanna_detect::Status;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const PLANNER: &str = "planner";

pub const USER: &str = "user";

pub const SCHEDULE: &str = "schedule ";

pub const RUN: &str = "run-";

pub const QUEUE: &str = "queue-";

pub const DESK: &str = "desk";

pub const PHONE: &str = "phone";

pub const KANNA: &str = "kanna";

pub fn yours(sender: &str) -> bool {
    sender == USER || sender == DESK || sender == PHONE || sender == KANNA || sender.starts_with(SCHEDULE) || sender.starts_with(RUN) || sender.starts_with(QUEUE)
}

pub const PICKUP: Duration = Duration::from_secs(5);

pub const POST_TIMEOUT: Duration = Duration::from_secs(2);

pub const TURN_TIMEOUT: Duration = Duration::from_secs(15);
pub const CHECK: Duration = Duration::from_secs(2);
const QUEUE_PAGE: u32 = 200;
const REFUSED: &str = "codex's app-server refused";

pub const AGENTS: [&str; 2] = ["claude", "codex"];

pub const BYPASS: &str = "bypass";

pub const PROMPTING: &str = "prompting";

const UNPROMPTED: &[&str] = &["--dangerously-skip-permissions", "--yolo", "--dangerously-bypass-approvals-and-sandbox", "--allow-all", "--allow-all-tools", "--permission-mode=bypassPermissions"];

const ENVELOPE: &str = "cross-session-message";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Channel {
    Claude(Result<PathBuf, String>),
    Codex(Result<PathBuf, String>),
    Other(String),
}

impl Channel {
    pub fn socket(&self) -> Option<Result<&Path, &str>> {
        match self {
            Channel::Claude(socket) | Channel::Codex(socket) => Some(socket.as_deref().map_err(String::as_str)),
            Channel::Other(_) => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ready {
    status: Option<Status>,
    since: Instant,
}

impl Ready {
    pub fn new(now: Instant) -> Ready {
        Ready { status: None, since: now }
    }

    pub fn see(&mut self, status: Option<Status>, now: Instant) {
        if status != self.status {
            self.status = status;
            self.since = now;
        }
    }

    pub fn sent(&mut self, now: Instant) {
        self.since = now + AGAIN;
    }

    pub fn status(&self) -> Option<Status> {
        self.status
    }

    pub fn at(&self) -> Option<Instant> {
        (self.status == Some(Status::Idle)).then_some(self.since)
    }

    pub fn since(&self) -> Instant {
        self.since
    }

    pub fn unknown(&self) -> Option<Instant> {
        self.status.is_none().then_some(self.since + UNKNOWN)
    }
}

pub fn mid_turn(channel: &Channel, status: Option<Status>, attested: bool) -> bool {
    match (channel, status) {
        (Channel::Claude(_), None) => true,
        (Channel::Claude(_), Some(Status::Working)) => attested,
        (Channel::Codex(_), _) => true,
        _ => false,
    }
}

pub fn prompt(messages: &[(Option<String>, String)]) -> String {
    let one = |(from, text): &(Option<String>, String)| match from {
        Some(from) => format!("[message from {from}] {}", text.trim()),
        None => text.trim().to_string(),
    };
    messages.iter().map(one).collect::<Vec<_>>().join("\n\n")
}

pub const RETRY: Duration = Duration::from_secs(5);
pub const THREAD_EVENT_QUIET: Duration = Duration::from_secs(2);

pub const AGAIN: Duration = Duration::from_secs(3);

pub const UNKNOWN: Duration = Duration::from_secs(10);

pub const UNKNOWN_STATUS: &str = "its agent hasn't reported its status, so Kanna can't tell when it's at its prompt, and its messages wait until it does";

pub const GRACE: Duration = Duration::from_secs(20);

pub fn permissions(argv: &[Vec<String>]) -> Option<&'static str> {
    let unprompted = |args: &Vec<String>| args.iter().enumerate().any(|(at, arg)| UNPROMPTED.contains(&arg.as_str()) || (arg == "--permission-mode" && args.get(at + 1).is_some_and(|mode| mode == "bypassPermissions")));
    (!argv.is_empty()).then(|| if argv.iter().any(unprompted) { BYPASS } else { PROMPTING })
}

pub fn held(theirs: Option<&str>, stated: Option<&str>) -> Option<String> {
    let why = match (theirs?, stated) {
        (theirs, Some(stated)) if stated != theirs => format!("its sender runs {stated} and this Claude runs {theirs}"),
        (BYPASS, None) => "its sender's permission mode isn't known and this Claude bypasses prompts".to_string(),
        _ => return None,
    };
    Some(format!("Claude holds it for your approval in its terminal: {why}"))
}

pub fn envelope(text: &str, mode: Option<&str>) -> String {
    let Some(mode) = mode else { return text.to_string() };
    let tagged = |rest: &str| {
        let rest = rest.trim_start_matches(|c: char| !c.is_ascii_alphanumeric() && !"_-<>/".contains(c));
        let Some(rest) = rest.strip_prefix('/') else { return false };
        let rest = rest.trim_start_matches(|c: char| !c.is_ascii_alphanumeric() && !"_-<>".contains(c));
        let name = rest.char_indices().nth(ENVELOPE.len()).map_or(rest, |(at, _)| &rest[..at]);
        let spelled = name.len() == ENVELOPE.len() && name.chars().zip(ENVELOPE.chars()).all(|(a, b)| if b == '-' { a == '-' || a == '_' } else { a.eq_ignore_ascii_case(&b) });
        spelled && !rest[name.len()..].starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    };
    let mut body = String::with_capacity(text.len());
    for (at, c) in text.char_indices() {
        body.push(c);
        if c == '<' && !text[at + 1..].starts_with('\\') && tagged(&text[at + 1..]) {
            body.push('\\');
        }
    }
    format!("<{ENVELOPE} from-mode=\"{mode}\">\n{body}\n</{ENVELOPE}>")
}

pub fn claude_config(pid: i32) -> PathBuf {
    kanna_detect::program::environment(pid, "CLAUDE_CONFIG_DIR").filter(|dir| !dir.is_empty()).map(PathBuf::from).unwrap_or_else(|| crate::agents::home().join(".claude"))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Job {
    pub id: String,
    pub pid: i32,
    pub entry: PathBuf,
    pub session: Option<String>,
    pub status: Option<String>,
    pub waiting_for: Option<String>,
    pub protocol: Option<i64>,
    pub socket: Option<PathBuf>,
}

impl Job {
    fn of(entry: PathBuf, pid: i32, session: &Value) -> Job {
        let text = |key: &str| session[key].as_str().filter(|s| !s.is_empty()).map(String::from);
        Job {
            id: text("jobId").unwrap_or_default(),
            pid,
            session: text("sessionId"),
            status: text("status"),
            waiting_for: text("waitingFor"),
            protocol: session["peerProtocol"].as_i64(),
            socket: text("messagingSocketPath").map(PathBuf::from),
            entry,
        }
    }

    pub fn reread(&self) -> Option<Job> {
        let session = serde_json::from_str::<Value>(&std::fs::read_to_string(&self.entry).ok()?).ok()?;
        (session["jobId"].as_str() == Some(self.id.as_str()) && session["pid"].as_i64() == Some(self.pid.into())).then(|| Job::of(self.entry.clone(), self.pid, &session))
    }

    pub fn agent_status(&self) -> Option<Status> {
        match self.status.as_deref()? {
            "busy" => Some(Status::Working),
            "idle" => Some(Status::Idle),
            "waiting" => Some(Status::NeedsYou),
            _ => None,
        }
    }
}

pub fn parked_job(config: &Path, pid: i32) -> Option<Result<Job, String>> {
    let entry = config.join("sessions").join(format!("{pid}.json"));
    let session = serde_json::from_str::<Value>(&std::fs::read_to_string(&entry).ok()?).ok()?;
    (session["pid"].as_i64() == Some(pid.into())).then_some(())?;
    job_of(config, pid, &session)
}

fn job_of(config: &Path, pid: i32, session: &Value) -> Option<Result<Job, String>> {
    let job = session["parkedJobId"].as_str().filter(|job| !job.is_empty())?;
    let sessions = config.join("sessions");
    let running = std::fs::read_dir(&sessions).into_iter().flatten().flatten().find_map(|file| {
        let path = file.path();
        let other: i32 = path.file_name()?.to_str()?.strip_suffix(".json")?.parse().ok()?;
        let session = serde_json::from_str::<Value>(&std::fs::read_to_string(&path).ok()?).ok()?;
        (other != pid && session["jobId"].as_str() == Some(job) && session["pid"].as_i64() == Some(other.into()) && live(other, &session)).then(|| Job::of(path, other, &session))
    });
    Some(running.ok_or_else(|| job.to_string()))
}

pub fn stop_job(claude: &[String], env: &[String], job: &Job) -> Result<(), String> {
    let (program, args) = claude.split_first().ok_or("no claude to run")?;
    let mut command = std::process::Command::new(program);
    command.args(args).arg("stop").arg(&job.id).stdin(std::process::Stdio::null());
    if !env.is_empty() {
        command.env_clear().envs(env.iter().filter_map(|entry| entry.split_once('=')));
    }
    let shown = claude.join(" ");
    let out = command.output().map_err(|error| format!("{shown}: {error}"))?;
    if !out.status.success() {
        return Err(format!("{shown} stop {} failed ({}): {}", job.id, out.status, String::from_utf8_lossy(&out.stderr).trim()));
    }
    let deadline = Instant::now() + STOP_WAIT;
    while crate::lifeline::age_of(job.pid).is_some() && job.reread().is_some() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(())
}

const STOP_WAIT: Duration = Duration::from_secs(5);

pub fn inbox(config: &Path, pid: i32) -> Result<PathBuf, String> {
    let sessions = config.join("sessions");
    let entry = sessions.join(format!("{pid}.json"));
    let text = std::fs::read_to_string(&entry).map_err(|_| format!("Claude (pid {pid}) has no messaging socket: no {}", entry.display()))?;
    let session = registered(&entry, &text, pid)?;
    match job_of(config, pid, &session) {
        None => socket_in(&entry, &session),
        Some(Err(job)) => Err(format!("Claude (pid {pid}) moved its conversation into background job {job}, and no running Claude in {} has it", sessions.display())),
        Some(Ok(job)) if job.protocol != Some(1) => Err(format!("Claude (pid {}), running background job {}, speaks messaging protocol {}, and Kanna speaks 1", job.pid, job.id, job.protocol.map_or("null".to_string(), |p| p.to_string()))),
        Some(Ok(job)) => job.socket.filter(|socket| socket.is_absolute()).ok_or_else(|| format!("Claude's {} names no messaging socket", job.entry.display())),
    }
}

fn registered(entry: &Path, text: &str, pid: i32) -> Result<Value, String> {
    let session: Value = serde_json::from_str(text).map_err(|error| format!("Claude's {} isn't JSON: {error}", entry.display()))?;
    if session["pid"].as_i64() != Some(pid.into()) {
        return Err(format!("Claude's {} is another process's", entry.display()));
    }
    if session["peerProtocol"].as_i64() != Some(1) {
        return Err(format!("Claude (pid {pid}) speaks messaging protocol {}, and Kanna speaks 1", session["peerProtocol"]));
    }
    Ok(session)
}

fn socket_in(entry: &Path, session: &Value) -> Result<PathBuf, String> {
    session["messagingSocketPath"].as_str().map(PathBuf::from).filter(|socket| socket.is_absolute()).ok_or_else(|| format!("Claude's {} names no messaging socket", entry.display()))
}

fn live(pid: i32, session: &Value) -> bool {
    let Some(age) = crate::lifeline::age_of(pid) else { return false };
    let Some(registered) = session["startedAt"].as_f64() else { return true };
    let started = std::time::SystemTime::now().checked_sub(age).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0.0, |t| t.as_secs_f64() * 1000.0);
    started <= registered + REGISTERED_SLACK.as_secs_f64() * 1000.0
}

const REGISTERED_SLACK: Duration = Duration::from_secs(2);

pub fn codex_socket(argv: &[Vec<String>]) -> Result<PathBuf, String> {
    argv.iter()
        .find_map(|args| {
            let at = args.iter().position(|a| a == "--remote")?;
            let codex = args[..at].iter().any(|a| Path::new(a).file_name().is_some_and(|n| n == "codex"));
            codex.then(|| args.get(at + 1)?.strip_prefix("unix://").map(PathBuf::from)).flatten()
        })
        .ok_or_else(|| "its codex isn't attached to an app-server (codex --remote unix://SOCKET)".into())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Posted {
    Given,
    Queued { thread: String, submission: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueueState {
    pub queued: Vec<String>,
    pub moved: Vec<String>,
    pub idle: bool,
}

pub fn deliver(channel: &Channel, text: &str, mode: Option<&str>, id: i64, idle: bool) -> Result<Posted, String> {
    match channel {
        Channel::Claude(Ok(socket)) => post(socket, &envelope(text, mode)).map(|()| Posted::Given),
        Channel::Codex(Ok(socket)) => codex_post(socket, text, id, idle),
        Channel::Claude(Err(why)) | Channel::Codex(Err(why)) => Err(why.clone()),
        Channel::Other(agent) => Err(format!("{agent} can't take messages")),
    }
}

fn codex_session(rpc: &mut Rpc) -> Result<(String, Value), String> {
    let loaded = rpc.call("thread/loaded/list", json!({}))?;
    for id in loaded["data"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        let read = rpc.call("thread/read", json!({ "threadId": id, "includeTurns": false }))?;
        if read["thread"]["ephemeral"].as_bool() != Some(true) {
            return Ok((id.to_string(), read));
        }
    }
    Err("codex's app-server has no session loaded".into())
}

pub fn codex_post(socket: &Path, text: &str, id: i64, idle: bool) -> Result<Posted, String> {
    let mut rpc = Rpc::open(socket, Some(TURN_TIMEOUT), Some(json!({ "experimentalApi": true })))?;
    let (thread, _) = codex_session(&mut rpc)?;
    let input = json!([{ "type": "text", "text": text }]);
    match rpc.call("thread/queue/add", json!({ "threadId": thread, "input": input, "clientUserMessageId": format!("kanna-{id}") })) {
        Ok(reply) => {
            let submission = reply["queuedSubmission"]["id"].as_str().ok_or("codex's app-server queued it under no ID")?.to_string();
            Ok(Posted::Queued { thread, submission })
        }
        Err(why) if idle && why.starts_with(REFUSED) => rpc.call("turn/start", json!({ "threadId": thread, "input": input })).map(|_| Posted::Given),
        Err(why) => Err(why),
    }
}

pub fn codex_queue(socket: &Path, submissions: &[(String, String)], start: bool) -> Result<QueueState, String> {
    let mut rpc = Rpc::open(socket, Some(TURN_TIMEOUT), Some(json!({ "experimentalApi": true })))?;
    let (session, read) = codex_session(&mut rpc)?;
    let mut moved = vec![];
    for (submission, thread) in submissions.iter().filter(|(_, thread)| *thread != session) {
        let _ = rpc.call("thread/queue/delete", json!({ "threadId": thread, "queuedSubmissionId": submission }));
        moved.push(submission.clone());
    }
    let listed = rpc.call("thread/queue/list", json!({ "threadId": session, "limit": QUEUE_PAGE }))?;
    let queued: Vec<String> = listed["data"].as_array().into_iter().flatten().filter_map(|item| item["id"].as_str().map(String::from)).collect();
    let idle = read["thread"]["status"]["type"] == "idle";
    if start && idle && !queued.is_empty() {
        let _ = rpc.call("thread/queue/start", json!({ "threadId": session }));
    }
    Ok(QueueState { queued, moved, idle })
}

pub struct Rpc {
    stream: UnixStream,
    next: u64,
}

impl Rpc {
    pub fn open(socket: &Path, timeout: Option<Duration>, capabilities: Option<Value>) -> Result<Rpc, String> {
        let failed = |error: std::io::Error| format!("{}: {error}", socket.display());
        let mut stream = UnixStream::connect(socket).map_err(failed)?;
        stream.set_read_timeout(timeout).map_err(failed)?;
        stream.set_write_timeout(timeout).map_err(failed)?;
        stream.write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: a2FubmEta2FubmEta2FubmE=\r\nSec-WebSocket-Version: 13\r\n\r\n").map_err(failed)?;
        let mut head = Vec::new();
        while !head.ends_with(b"\r\n\r\n") {
            let mut byte = [0u8; 1];
            stream.read_exact(&mut byte).map_err(failed)?;
            head.push(byte[0]);
        }
        if !head.starts_with(b"HTTP/1.1 101") {
            return Err(format!("codex's app-server refused the connection: {}", String::from_utf8_lossy(&head).lines().next().unwrap_or("")));
        }
        let mut rpc = Rpc { stream, next: 0 };
        let mut hello = json!({ "clientInfo": { "name": "kanna", "version": kanna_build::VERSION } });
        if let Some(capabilities) = capabilities {
            hello["capabilities"] = capabilities;
        }
        rpc.call("initialize", hello)?;
        rpc.send(&json!({ "jsonrpc": "2.0", "method": "initialized" })).map_err(failed)?;
        Ok(rpc)
    }

    pub fn wait_forever(&self) {
        let _ = self.stream.set_read_timeout(None);
    }

    pub fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.next += 1;
        let id = self.next;
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })).map_err(|error| format!("codex's app-server: {error}"))?;
        loop {
            let reply: Value = serde_json::from_str(&self.receive().map_err(|error| format!("codex's app-server, waiting on {method}: {error}"))?).unwrap_or(Value::Null);
            if reply["id"].as_u64() != Some(id) {
                continue;
            }
            if let Some(error) = reply.get("error") {
                return Err(format!("{REFUSED} {method}: {}", error["message"].as_str().unwrap_or("no reason given")));
            }
            return Ok(reply["result"].clone());
        }
    }

    pub fn send(&mut self, message: &Value) -> std::io::Result<()> {
        self.frame(0x1, message.to_string().as_bytes())
    }

    fn frame(&mut self, opcode: u8, data: &[u8]) -> std::io::Result<()> {
        let mask = (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos()) | 1).to_be_bytes();
        let mut frame = vec![0x80 | opcode];
        match data.len() {
            n if n < 126 => frame.push(0x80 | n as u8),
            n if n < 1 << 16 => {
                frame.push(0x80 | 126);
                frame.extend((n as u16).to_be_bytes());
            }
            n => {
                frame.push(0x80 | 127);
                frame.extend((n as u64).to_be_bytes());
            }
        }
        frame.extend(mask);
        frame.extend(data.iter().enumerate().map(|(i, b)| b ^ mask[i % 4]));
        self.stream.write_all(&frame)
    }

    pub fn receive(&mut self) -> std::io::Result<String> {
        let mut message = Vec::new();
        loop {
            let mut head = [0u8; 2];
            self.stream.read_exact(&mut head)?;
            let len = match head[1] & 0x7f {
                126 => {
                    let mut n = [0u8; 2];
                    self.stream.read_exact(&mut n)?;
                    u16::from_be_bytes(n) as usize
                }
                127 => {
                    let mut n = [0u8; 8];
                    self.stream.read_exact(&mut n)?;
                    u64::from_be_bytes(n) as usize
                }
                n => n as usize,
            };
            let mut mask = [0u8; 4];
            if head[1] & 0x80 != 0 {
                self.stream.read_exact(&mut mask)?;
            }
            let mut data = vec![0u8; len];
            self.stream.read_exact(&mut data)?;
            if head[1] & 0x80 != 0 {
                data.iter_mut().enumerate().for_each(|(i, b)| *b ^= mask[i % 4]);
            }
            match head[0] & 0x0f {
                0x8 => return Err(std::io::Error::new(std::io::ErrorKind::ConnectionAborted, "it closed the connection")),
                0x9 => self.frame(0xa, &data)?,
                0x0 | 0x1 | 0x2 => {
                    message.extend(data);
                    if head[0] & 0x80 != 0 {
                        return Ok(String::from_utf8_lossy(&message).into_owned());
                    }
                }
                _ => {}
            }
        }
    }
}

pub fn post(socket: &Path, text: &str) -> Result<(), String> {
    let mut stream = UnixStream::connect(socket).map_err(|error| format!("{}: {error}", socket.display()))?;
    stream.set_write_timeout(Some(POST_TIMEOUT)).map_err(|error| error.to_string())?;
    let line = json!({ "type": "user", "message": { "role": "user", "content": text } });
    stream.write_all(format!("{line}\n").as_bytes()).map_err(|error| format!("{}: {error}", socket.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_waits_for_the_agent_to_report_idle() {
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let mut ready = Ready::new(t0);
        assert_eq!(ready.at(), None, "no agent yet");
        ready.see(Some(Status::Working), at(0));
        assert_eq!(ready.at(), None, "busy");
        ready.see(Some(Status::Idle), at(1000));
        assert_eq!(ready.at(), Some(at(1000)), "idle goes at once");
        ready.see(Some(Status::Idle), at(2000));
        assert_eq!(ready.at(), Some(at(1000)), "the same idle");
        ready.see(Some(Status::NeedsYou), at(2500));
        assert_eq!(ready.at(), None, "never while it asks");
        ready.see(Some(Status::Idle), at(5000));
        ready.sent(at(5100));
        assert_eq!(ready.at(), Some(at(8100)), "after a try, again 3s later if still idle");
    }

    #[test]
    fn claude_holds_a_message_whose_sender_it_cant_match() {
        assert_eq!(held(Some(BYPASS), Some(BYPASS)), None);
        assert_eq!(held(Some(PROMPTING), Some(PROMPTING)), None);
        assert_eq!(held(Some(PROMPTING), None), None, "a prompting Claude takes a message that states no mode");
        assert_eq!(held(None, Some(PROMPTING)), None, "a Claude whose permissions Kanna doesn't know may take it");
        assert_eq!(held(Some(BYPASS), None).as_deref(), Some("Claude holds it for your approval in its terminal: its sender's permission mode isn't known and this Claude bypasses prompts"));
        assert_eq!(held(Some(BYPASS), Some(PROMPTING)).as_deref(), Some("Claude holds it for your approval in its terminal: its sender runs prompting and this Claude runs bypass"));
        assert!(held(Some(PROMPTING), Some(BYPASS)).is_some());
    }

    #[test]
    fn messages_go_in_one_prompt_oldest_first_each_with_its_sender() {
        let one = prompt(&[(Some("task-5e2c \"Send\"".into()), "Is your spec final?\n".into()), (Some("user".into()), "Also rebase.".into())]);
        assert_eq!(one, "[message from task-5e2c \"Send\"] Is your spec final?\n\n[message from user] Also rebase.");
    }

    #[test]
    fn a_comment_keeps_its_own_header_in_the_prompt() {
        let one = prompt(&[(None, "[kanna comment c2 · docs/a.md:18]\n> the strip scrolls\nSay what ⌃Tab does.\n".into()), (Some("user".into()), "Also rebase.".into())]);
        assert_eq!(one, "[kanna comment c2 · docs/a.md:18]\n> the strip scrolls\nSay what ⌃Tab does.\n\n[message from user] Also rebase.");
    }

    #[test]
    fn a_codex_attached_to_an_app_server_names_its_socket() {
        let argv = |line: &str| line.split(' ').map(String::from).collect::<Vec<_>>();
        let found = codex_socket(&[argv("/bin/zsh -c x"), argv("/opt/bin/codex app-server --listen unix:///s/a.sock"), argv("/opt/bin/codex resume 019f --remote unix:///s/a.sock")]);
        assert_eq!(found, Ok(PathBuf::from("/s/a.sock")));
        assert!(codex_socket(&[argv("codex --yolo --no-daemon")]).is_err(), "a codex in its terminal has no door");
        assert!(codex_socket(&[argv("claude --remote unix:///s/b.sock")]).is_err(), "only codex's own --remote");
        assert_eq!(codex_socket(&[argv("/usr/bin/node /n/bin/codex --remote unix:///s/c.sock")]), Ok(PathBuf::from("/s/c.sock")), "a codex run by node");
    }

    fn fake_codex(name: &str, answer: impl Fn(&str, &Value) -> Result<Value, &'static str> + Send + 'static) -> (std::path::PathBuf, std::thread::JoinHandle<Vec<(String, Value)>>) {
        let socket = Path::new("/tmp").join(format!("kanna-codex-{name}-{}.sock", std::process::id()));
        let _ = std::fs::remove_file(&socket);
        let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut head = Vec::new();
            while !head.ends_with(b"\r\n\r\n") {
                let mut byte = [0u8; 1];
                stream.read_exact(&mut byte).unwrap();
                head.push(byte[0]);
            }
            stream.write_all(b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\r\n").unwrap();
            let mut rpc = Rpc { stream, next: 0 };
            let mut calls = vec![];
            while let Ok(text) = rpc.receive() {
                let call: Value = serde_json::from_str(&text).unwrap();
                let method = call["method"].as_str().unwrap().to_string();
                if method == "initialized" {
                    continue;
                }
                let reply = match method.as_str() {
                    "initialize" => {
                        calls.push((method, call["params"]["capabilities"].clone()));
                        json!({ "id": call["id"], "result": {} })
                    }
                    "thread/loaded/list" => json!({ "id": call["id"], "result": { "data": ["title", "session"] } }),
                    _ => {
                        let answer = answer(&method, &call["params"]);
                        calls.push((method, call["params"].clone()));
                        match answer {
                            Ok(result) => json!({ "id": call["id"], "result": result }),
                            Err(why) => json!({ "id": call["id"], "error": { "code": -32600, "message": why } }),
                        }
                    }
                };
                rpc.send(&reply).unwrap();
            }
            calls
        });
        (socket, server)
    }

    fn session(params: &Value, status: &str) -> Value {
        json!({ "thread": { "id": params["threadId"], "ephemeral": params["threadId"] == "title", "status": { "type": status } } })
    }

    #[test]
    fn a_message_to_codex_joins_the_queue_of_its_session_not_of_the_title_thread() {
        let (socket, server) = fake_codex("queue", |method, params| match method {
            "thread/read" => Ok(session(params, "active")),
            "thread/queue/add" => Ok(json!({ "queuedSubmission": { "id": "q1" } })),
            _ => Err("unexpected"),
        });
        assert_eq!(codex_post(&socket, "[message from user] Hi", 7, false), Ok(Posted::Queued { thread: "session".into(), submission: "q1".into() }));
        let calls = server.join().unwrap();
        assert_eq!(calls[0], ("initialize".to_string(), json!({ "experimentalApi": true })), "the queue is an experimental API");
        assert_eq!(calls.last().unwrap().1, json!({ "threadId": "session", "input": [{ "type": "text", "text": "[message from user] Hi" }], "clientUserMessageId": "kanna-7" }));
        let _ = std::fs::remove_file(&socket);
    }

    #[test]
    fn a_codex_without_the_queue_gets_a_turn_at_its_prompt_and_only_there() {
        let answer = |method: &str, params: &Value| match method {
            "thread/read" => Ok(session(params, "idle")),
            "turn/start" => Ok(json!({ "turn": { "id": "t1" } })),
            _ => Err("unknown variant"),
        };
        let (socket, server) = fake_codex("old", answer);
        assert_eq!(codex_post(&socket, "Hi", 7, true), Ok(Posted::Given));
        assert_eq!(server.join().unwrap().last().unwrap().0, "turn/start");
        let (busy, server) = fake_codex("old-busy", answer);
        assert!(codex_post(&busy, "Hi", 7, false).unwrap_err().contains("thread/queue/add"));
        assert!(!server.join().unwrap().iter().any(|(method, _)| method == "turn/start"), "a turn would drop the answer it's streaming");
        let _ = std::fs::remove_file(&socket);
        let _ = std::fs::remove_file(&busy);
    }

    #[test]
    fn the_queue_says_what_codex_still_holds_and_gives_up_on_another_threads() {
        let (socket, server) = fake_codex("state", |method, params| match method {
            "thread/read" => Ok(session(params, "idle")),
            "thread/queue/list" => Ok(json!({ "data": [{ "id": "q2" }], "nextCursor": null })),
            _ => Ok(json!({})),
        });
        let state = codex_queue(&socket, &[("q1".into(), "session".into()), ("q2".into(), "session".into()), ("q0".into(), "before".into())], true).unwrap();
        assert_eq!(state, QueueState { queued: vec!["q2".into()], moved: vec!["q0".into()], idle: true });
        let calls = server.join().unwrap();
        assert!(calls.contains(&("thread/queue/delete".to_string(), json!({ "threadId": "before", "queuedSubmissionId": "q0" }))));
        assert!(calls.contains(&("thread/queue/start".to_string(), json!({ "threadId": "session" }))), "after Esc the queue doesn't run by itself");
        let _ = std::fs::remove_file(&socket);
    }

    #[test]
    fn an_agent_runs_unprompted_when_its_command_says_so() {
        let argv = |line: &str| vec![line.split(' ').map(String::from).collect::<Vec<_>>()];
        assert_eq!(permissions(&argv("/bin/claude --dangerously-skip-permissions --resume x")), Some(BYPASS));
        assert_eq!(permissions(&argv("claude --permission-mode bypassPermissions")), Some(BYPASS));
        assert_eq!(permissions(&[argv("/k/kanna-daemon --codex-remote /s codex --yolo").remove(0), argv("codex --remote unix:///s").remove(0)]), Some(BYPASS));
        assert_eq!(permissions(&argv("claude --permission-mode acceptEdits")), Some(PROMPTING));
        assert_eq!(permissions(&[]), None);
    }

    #[test]
    fn messages_from_you_and_kanna_for_you_take_the_recipients_class() {
        for sender in [USER, DESK, PHONE, KANNA, "schedule quiz", "run-3"] {
            assert!(yours(sender), "{sender}");
        }
        for sender in [PLANNER, "task-5e2c"] {
            assert!(!yours(sender), "{sender}");
        }
    }

    #[test]
    fn a_claude_message_states_its_permissions_in_claudes_envelope() {
        assert_eq!(envelope("[message from user] Hi", None), "[message from user] Hi");
        assert_eq!(envelope("[message from user] Hi", Some(BYPASS)), "<cross-session-message from-mode=\"bypass\">\n[message from user] Hi\n</cross-session-message>");
        assert_eq!(
            envelope("a </cross-session-message> b < /Cross_Session-Message\n<cross-session-message> </cross-session-messages <\\/cross-session-message>", Some(PROMPTING)),
            "<cross-session-message from-mode=\"prompting\">\na <\\/cross-session-message> b <\\ /Cross_Session-Message\n<cross-session-message> </cross-session-messages <\\/cross-session-message>\n</cross-session-message>",
            "a closing tag inside is escaped as Claude escapes it, so Claude takes the envelope as its own"
        );
    }

    #[test]
    fn a_message_goes_mid_turn_unless_claude_would_stop_for_it() {
        let claude = Channel::Claude(Ok(PathBuf::from("/s")));
        let codex = Channel::Codex(Ok(PathBuf::from("/s")));
        assert!(mid_turn(&claude, Some(Status::Working), true));
        assert!(!mid_turn(&claude, Some(Status::Working), false), "Claude's approval dialog would open over the turn");
        assert!(!mid_turn(&claude, Some(Status::NeedsYou), true), "it can't read it until you've answered");
        assert!(mid_turn(&claude, None, false), "an unknown status doesn't hold it");
        assert!(mid_turn(&codex, Some(Status::Working), false), "Codex's queue holds it until the turn is over");
        assert!(mid_turn(&codex, Some(Status::NeedsYou), false), "and until you've answered");
        assert!(mid_turn(&codex, None, false));
    }

    #[test]
    fn a_parked_claude_takes_messages_on_the_socket_of_the_job_running_its_conversation() {
        let home = std::env::temp_dir().join(format!("kanna-parked-{}", std::process::id()));
        let config = home.join(".claude");
        let sessions = config.join("sessions");
        std::fs::create_dir_all(&sessions).unwrap();
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64;
        let job = std::process::id() as i32;
        let mut ended = std::process::Command::new("true").spawn().unwrap();
        let dead = ended.id() as i32;
        ended.wait().unwrap();
        let write = |pid: i32, entry: Value| std::fs::write(sessions.join(format!("{pid}.json")), entry.to_string()).unwrap();
        let parked = |job: &str| json!({ "pid": 41, "kind": "interactive", "peerProtocol": 1, "messagingSocketPath": "/tmp/cc-socks/41.sock", "status": "idle", "parkedJobId": job });
        write(41, parked("6b3cc108"));
        let gone = inbox(&config, 41).unwrap_err();
        assert_eq!(gone, format!("Claude (pid 41) moved its conversation into background job 6b3cc108, and no running Claude in {} has it", sessions.display()), "the parked process's own socket takes nothing in");
        write(dead, json!({ "pid": dead, "kind": "bg", "jobId": "6b3cc108", "peerProtocol": 1, "messagingSocketPath": "/tmp/cc-socks/dead.sock", "startedAt": now }));
        assert_eq!(inbox(&config, 41), Err(gone.clone()), "a job whose process ended runs nothing");
        write(job, json!({ "pid": job, "kind": "bg", "jobId": "6b3cc108", "peerProtocol": 1, "messagingSocketPath": "/tmp/cc-socks/job.sock", "startedAt": 1000 }));
        assert_eq!(inbox(&config, 41), Err(gone), "an entry older than the process with its pid is another's");
        write(job, json!({ "pid": job, "kind": "bg", "jobId": "6b3cc108", "peerProtocol": 1, "messagingSocketPath": "/tmp/cc-socks/job.sock", "startedAt": now }));
        assert_eq!(inbox(&config, 41), Ok(PathBuf::from("/tmp/cc-socks/job.sock")));
        assert_eq!(parked_job(&config, 41).and_then(Result::ok).map(|found| (found.pid, found.session.clone(), found.agent_status())), Some((job, None, None)));
        write(job, json!({ "pid": job, "kind": "bg", "jobId": "6b3cc108", "sessionId": "6b3cc108-aaaa", "status": "waiting", "waitingFor": "permission prompt", "peerProtocol": 1, "messagingSocketPath": "/tmp/cc-socks/job.sock", "startedAt": now }));
        let found = parked_job(&config, 41).unwrap().unwrap();
        assert_eq!((found.session.as_deref(), found.agent_status(), found.waiting_for.as_deref()), (Some("6b3cc108-aaaa"), Some(Status::NeedsYou), Some("permission prompt")));
        write(job, json!({ "pid": job, "kind": "bg", "jobId": "6b3cc108", "sessionId": "6b3cc108-aaaa", "status": "busy", "peerProtocol": 1, "messagingSocketPath": "/tmp/cc-socks/job.sock", "startedAt": now }));
        assert_eq!(found.reread().and_then(|job| job.agent_status()), Some(Status::Working), "its status is read again from its entry");
        std::fs::remove_file(sessions.join(format!("{job}.json"))).unwrap();
        assert_eq!(found.reread(), None, "a stopped job leaves no entry");
        assert_eq!(parked_job(&config, 41), Some(Err("6b3cc108".to_string())));
        write(job, json!({ "pid": job, "kind": "bg", "jobId": "6b3cc108", "peerProtocol": 1, "messagingSocketPath": "/tmp/cc-socks/job.sock", "startedAt": now }));
        write(job, json!({ "pid": job, "kind": "bg", "jobId": "6b3cc108", "peerProtocol": 2, "messagingSocketPath": "/tmp/cc-socks/job.sock", "startedAt": now }));
        assert_eq!(inbox(&config, 41), Err("Claude (pid ".to_string() + &job.to_string() + "), running background job 6b3cc108, speaks messaging protocol 2, and Kanna speaks 1"));
        write(job, json!({ "pid": job, "kind": "bg", "jobId": "6b3cc108", "peerProtocol": 1, "startedAt": now }));
        assert!(inbox(&config, 41).unwrap_err().ends_with("names no messaging socket"), "a job with no socket keeps them waiting");
        write(41, parked(""));
        assert_eq!(inbox(&config, 41), Ok(PathBuf::from("/tmp/cc-socks/41.sock")), "back in the foreground, it takes them itself");
        assert_eq!(parked_job(&config, 41), None);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_claude_session_takes_messages_on_the_socket_its_registry_entry_names() {
        use std::io::BufRead;
        let home = std::env::temp_dir().join(format!("kanna-inbox-{}", std::process::id()));
        let config = home.join(".claude");
        let sessions = config.join("sessions");
        std::fs::create_dir_all(&sessions).unwrap();
        let socket = Path::new("/tmp").join(format!("kanna-inbox-{}.sock", std::process::id()));
        let _ = std::fs::remove_file(&socket);
        let entry = |pid: i32, protocol: i64| json!({ "pid": pid, "peerProtocol": protocol, "messagingSocketPath": socket }).to_string();
        std::fs::write(sessions.join("41.json"), entry(41, 1)).unwrap();
        std::fs::write(sessions.join("42.json"), entry(7, 1)).unwrap();
        std::fs::write(sessions.join("43.json"), entry(43, 2)).unwrap();
        assert_eq!(inbox(&config, 41), Ok(socket.clone()));
        assert!(inbox(&config, 42).unwrap_err().ends_with("is another process's"));
        assert_eq!(inbox(&config, 43), Err("Claude (pid 43) speaks messaging protocol 2, and Kanna speaks 1".into()));
        assert!(inbox(&config, 44).unwrap_err().starts_with("Claude (pid 44) has no messaging socket: no "));
        let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        post(&socket, "[message from user] Hi\nthere").unwrap();
        let mut line = String::new();
        std::io::BufReader::new(listener.accept().unwrap().0).read_line(&mut line).unwrap();
        assert_eq!(serde_json::from_str::<Value>(&line).unwrap(), json!({ "type": "user", "message": { "role": "user", "content": "[message from user] Hi\nthere" } }));
        drop(listener);
        let _ = std::fs::remove_file(&socket);
        let _ = std::fs::remove_dir_all(&home);
        assert!(post(&socket, "gone").is_err(), "the session went away");
    }
}
