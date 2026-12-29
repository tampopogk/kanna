#![allow(dead_code)]

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

const DAEMON: &str = env!("CARGO_BIN_EXE_kanna-daemon");

fn keeper_binary() -> PathBuf {
    let keeper = Path::new(DAEMON).with_file_name("kanna-keeper");
    if !keeper.exists() {
        let profile = match keeper.parent().and_then(Path::file_name).and_then(|d| d.to_str()) {
            Some("debug") | None => "dev",
            Some(dir) => dir,
        };
        let status = Command::new(env!("CARGO")).args(["build", "--profile", profile, "-p", "kanna-keeper"]).status().unwrap();
        assert!(status.success(), "building kanna-keeper failed");
    }
    keeper
}

pub struct Instance {
    pub dir: PathBuf,
    pub daemon: Child,
    env: Vec<(String, String)>,
}

impl Instance {
    pub fn start() -> Instance {
        Instance::start_with(&[])
    }

    pub fn start_with(env: &[(&str, &str)]) -> Instance {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!("kd{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::SeqCst)));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let dir = dir.canonicalize().unwrap();
        let env: Vec<(String, String)> = env.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        let daemon = spawn_daemon(&dir, &env);
        let instance = Instance { daemon, dir, env };
        instance.wait_until_serving();
        instance
    }

    pub fn stop(&mut self, signal: i32) {
        unsafe { libc::kill(self.pid(), signal) };
        let _ = self.daemon.wait();
    }

    pub fn records(&self, flags: rusqlite::OpenFlags) -> rusqlite::Connection {
        rusqlite::Connection::open_with_flags(self.dir.join("state/kanna.db"), flags).unwrap()
    }

    pub fn saved(&self) -> Value {
        let db = self.records(rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY);
        let mut rows = db.prepare("select id, pane, keeper, state, doc from terminals").unwrap();
        let mut terminals: Vec<Value> = rows
            .query_map([], |r| {
                let doc: String = r.get(4)?;
                let mut record: Value = serde_json::from_str(&doc).unwrap();
                for (n, key) in ["id", "pane", "keeper", "state"].into_iter().enumerate() {
                    record[key] = Value::String(r.get(n)?);
                }
                Ok(record)
            })
            .unwrap()
            .map(Result::unwrap)
            .collect();
        terminals.sort_by_key(|t| t["pane"].as_str().and_then(|p| p.strip_prefix("term-")).and_then(|n| n.parse::<u64>().ok()));
        let counters = db.query_row("select value from meta where key = 'terminal_counters'", [], |r| r.get::<_, String>(0)).map_or(Value::Null, |text| serde_json::from_str(&text).unwrap());
        json!({ "counters": counters, "terminals": terminals })
    }

    pub fn start_again(&mut self) {
        self.daemon = spawn_daemon(&self.dir, &self.env);
        self.wait_until_serving();
    }

    fn wait_until_serving(&self) {
        wait_for("the daemon's socket", || UnixStream::connect(self.socket()).is_ok());
        let reply = self.call("list", json!({}));
        assert!(reply["panes"].is_array(), "the daemon didn't serve: {reply}");
    }

    pub fn start_again_within(&mut self, wait: Duration) {
        self.daemon = spawn_daemon(&self.dir, &self.env);
        let deadline = Instant::now() + wait;
        while UnixStream::connect(self.socket()).is_err() {
            assert!(Instant::now() < deadline, "timed out waiting for the daemon's socket: {}", self.log());
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    pub fn start_on(&mut self, listener: std::os::fd::OwnedFd) {
        use std::os::fd::AsRawFd;
        use std::os::unix::process::CommandExt;
        let fd = listener.as_raw_fd();
        let mut command = daemon_command(&self.dir, &self.env);
        command.env("KANNA_LISTEN_FD", "3");
        unsafe {
            command.pre_exec(move || {
                if fd == 3 {
                    libc::fcntl(3, libc::F_SETFD, 0);
                } else if libc::dup2(fd, 3) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        self.daemon = command.spawn().unwrap();
        drop(listener);
    }

    pub fn restart(&mut self, signal: i32) {
        self.stop(signal);
        self.start_again();
    }

    pub fn socket(&self) -> PathBuf {
        self.dir.join("kanna.sock")
    }

    pub fn keeper_pid(&self) -> i32 {
        std::fs::read_to_string(self.dir.join("state/keeper.pid")).unwrap().trim().parse().unwrap()
    }

    pub fn pid(&self) -> i32 {
        self.daemon.id() as i32
    }

    pub fn call(&self, cmd: &str, args: Value) -> Value {
        call(&self.socket(), cmd, args)
    }

    pub fn open(&self, name: &str, cmd: Option<&str>) -> String {
        let mut args = json!({"type": "term", "name": name});
        if let Some(cmd) = cmd {
            args["cmd"] = json!(cmd);
        }
        let opened = self.call("open", args);
        opened["pane"]["terminal"].as_str().unwrap_or_else(|| panic!("no terminal in {opened}")).to_string()
    }

    pub fn pane(&self, name: &str) -> Value {
        let list = self.call("list", json!({}));
        list["panes"].as_array().unwrap().iter().find(|p| p["name"] == name).cloned().unwrap_or(Value::Null)
    }

    pub fn pane_of(&self, terminal: &str) -> String {
        let list = self.call("list", json!({}));
        list["panes"].as_array().unwrap().iter().find(|p| p["terminal"] == terminal).and_then(|p| p["id"].as_str()).unwrap_or(terminal).to_string()
    }

    pub fn screen(&self, terminal: &str) -> String {
        self.call("read", json!({"pane": self.pane_of(terminal)}))["text"].as_str().unwrap_or("").to_string()
    }

    pub fn log(&self) -> String {
        std::fs::read_to_string(self.dir.join("daemon.log")).unwrap_or_default()
    }

    pub fn rss_mb(&self) -> u64 {
        let out = Command::new("ps").args(["-o", "rss=", "-p", &self.pid().to_string()]).output().unwrap();
        String::from_utf8_lossy(&out.stdout).trim().parse::<u64>().unwrap_or(0) / 1024
    }

    pub fn ptys_open(&self) -> usize {
        let out = Command::new("lsof").args(["-n", "-P", "-p", &self.pid().to_string()]).output().unwrap();
        String::from_utf8_lossy(&out.stdout).lines().filter(|l| l.contains("ptmx") || l.contains("/dev/ptmx")).count()
    }

    pub fn app(&self) -> App {
        App::connect(&self.socket())
    }

}

impl Drop for Instance {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
        if let Some(keeper) = std::fs::read_to_string(self.dir.join("state/keeper.pid")).ok().and_then(|p| p.trim().parse::<i32>().ok()).filter(|p| *p > 0) {
            stop_process(keeper);
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn stop_process(pid: i32) {
    unsafe { libc::kill(pid, libc::SIGTERM) };
    let deadline = Instant::now() + Duration::from_secs(5);
    while alive(pid as i64) {
        if Instant::now() >= deadline {
            unsafe { libc::kill(pid, libc::SIGKILL) };
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn spawn_daemon(dir: &Path, env: &[(String, String)]) -> Child {
    daemon_command(dir, env).spawn().unwrap()
}

fn daemon_command(dir: &Path, env: &[(String, String)]) -> Command {
    let log = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("daemon.log")).unwrap();
    let mut command = Command::new(DAEMON);
    command.env_clear();
    for key in ["PATH", "USER", "LOGNAME", "TMPDIR"] {
        if let Some(value) = std::env::var_os(key) {
            command.env(key, value);
        }
    }
    command
        .env("HOME", dir.join("home"))
        .env("SHELL", "/bin/sh")
        .env("KANNA_SOCKET", dir.join("kanna.sock"))
        .env("KANNA_STATE_DIR", dir.join("state"))
        .env("KANNA_KEEPER", keeper_binary())
        .env("KANNA_KEEPER_CLOSE_GRACE_MS", "300")
        .env("KANNA_MACHINE_MDNS", "0")
        .env("KANNA_MACHINE_PORT", "0")
        .env("KANNA_E2E_OWNER", std::process::id().to_string())
        .envs(env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(log);
    command
}

pub struct App {
    pub stream: UnixStream,
    reader: BufReader<UnixStream>,
    pub view: Value,
    pub shows: bool,
    pub acks: bool,
    pub hello: Value,
}

impl App {
    pub fn connect(socket: &Path) -> App {
        App::connect_with(socket, json!([]))
    }

    pub fn connect_with(socket: &Path, panes: Value) -> App {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let mut app = App::raw(socket);
            app.send(json!({"id": 0, "cmd": "app.hello", "args": {"pid": std::process::id(), "protocol": kanna_build::PROTOCOL, "panes": panes}}));
            let hello = app.next().expect("no answer to app.hello");
            if hello["ok"] == true {
                app.hello = hello;
                return app;
            }
            assert!(hello["error"]["code"] == "app_attached" && Instant::now() < deadline, "{hello}");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    pub fn raw(socket: &Path) -> App {
        let stream = UnixStream::connect(socket).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let reader = BufReader::new(stream.try_clone().unwrap());
        App { stream, reader, view: Value::Null, shows: true, acks: true, hello: Value::Null }
    }

    pub fn answering(self) -> std::thread::JoinHandle<()> {
        self.stream.set_read_timeout(None).unwrap();
        let mut app = self;
        std::thread::spawn(move || while app.next().is_some() {})
    }

    pub fn send(&mut self, message: Value) {
        let mut line = message.to_string();
        line.push('\n');
        self.stream.write_all(line.as_bytes()).unwrap();
    }

    pub fn tell(&mut self, cmd: &str, args: Value) {
        self.send(json!({"cmd": cmd, "args": args}));
    }

    pub fn next(&mut self) -> Option<Value> {
        loop {
            let mut line = String::new();
            let message: Value = match self.reader.read_line(&mut line) {
                Ok(0) | Err(_) => return None,
                Ok(_) => serde_json::from_str(&line).unwrap(),
            };
            if message["id"] == 0 && message["ok"] == true {
                self.view = message["layout"].clone();
            }
            if message["cmd"] == "layout" {
                self.view = message["args"].clone();
            }
            if message["cmd"] == "output" && self.acks {
                let terminal = message["args"]["terminal"].clone();
                self.tell("taken", json!({"terminal": terminal}));
            }
            if message["cmd"] == "start" && self.shows {
                let pane = message["args"]["pane"]["id"].clone();
                self.tell("update", json!({"pane": pane, "state": "running"}));
            }
            if message["cmd"] == "app.front" {
                self.send(json!({"id": message["id"], "ok": true, "front": null}));
                continue;
            }
            if message["cmd"] == "app.snap" {
                let line = message["args"]["line"].as_u64().unwrap_or(1);
                let last = message["args"]["last"].as_u64().unwrap_or(line + 2);
                self.send(json!({"id": message["id"], "ok": true, "first": line, "last": last}));
                continue;
            }
            return Some(message);
        }
    }

    #[track_caller]
    pub fn until(&mut self, what: &str, mut wanted: impl FnMut(&Value) -> bool) -> Value {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            let message = self.next().unwrap_or_else(|| panic!("the daemon closed the link waiting for {what}"));
            if wanted(&message) {
                return message;
            }
        }
    }
}

pub fn call(socket: &Path, cmd: &str, args: Value) -> Value {
    request(socket, json!({"id": 1, "cmd": cmd, "args": args}))
}

pub fn request(socket: &Path, request: Value) -> Value {
    let mut stream = UnixStream::connect(socket).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    let mut line = request.to_string();
    line.push('\n');
    stream.write_all(line.as_bytes()).unwrap();
    let mut reply = String::new();
    BufReader::new(stream).read_line(&mut reply).unwrap();
    serde_json::from_str(&reply).unwrap()
}

pub fn is(message: &Value, cmd: &str, pane: &str) -> bool {
    message["cmd"] == cmd && message["args"]["terminal"] == pane
}

pub fn data(message: &Value) -> Vec<u8> {
    BASE64.decode(message["args"]["data"].as_str().unwrap_or("")).unwrap()
}

#[track_caller]
pub fn wait_for(what: &str, ready: impl FnMut() -> bool) {
    wait_within(Duration::from_secs(10), what, ready);
}

pub fn wait_within(wait: Duration, what: &str, mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + wait;
    while !ready() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

pub fn alive(pid: i64) -> bool {
    unsafe { libc::kill(pid as i32, 0) == 0 }
}
