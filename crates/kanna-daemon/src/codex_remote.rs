use crate::accounts::{self, Accounts, Credential};
use crate::messages::Rpc;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const FLAG: &str = "--codex-remote";

const STARTUP: Duration = Duration::from_secs(10);

const GRACE: Duration = Duration::from_secs(5);

const UNPROMPTED: &[&str] = &["--yolo", "--dangerously-bypass-approvals-and-sandbox"];

const UNPROMPTED_CONFIG: [&str; 4] = ["-c", "approval_policy=\"never\"", "-c", "sandbox_mode=\"danger-full-access\""];

pub fn command(helper: &str, dir: &str, agent: &str) -> String {
    format!("{helper} {FLAG} {dir} {agent}")
}

const EPHEMERAL: [&str; 2] = ["-c", "cli_auth_credentials_store=\"ephemeral\""];

const SOCKET_PATH_MAX: usize = 100;

pub fn socket(dir: &Path, pid: u32) -> PathBuf {
    let socket = dir.join("codex").join(format!("codex-{pid}.sock"));
    match socket.as_os_str().len() <= SOCKET_PATH_MAX {
        true => socket,
        false => short_dir().join(format!("codex-{pid}.sock")),
    }
}

fn private(folder: &Path) -> Result<(), String> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};
    let _ = std::fs::DirBuilder::new().recursive(true).mode(0o700).create(folder);
    let meta = std::fs::symlink_metadata(folder).map_err(|error| format!("{}: {error}", folder.display()))?;
    let mine = meta.is_dir() && !meta.file_type().is_symlink() && meta.uid() == unsafe { libc::getuid() };
    if mine && meta.mode() & 0o077 != 0 {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700));
    }
    let meta = std::fs::symlink_metadata(folder).map_err(|error| format!("{}: {error}", folder.display()))?;
    match mine && !meta.file_type().is_symlink() && meta.mode() & 0o077 == 0 {
        true => Ok(()),
        false => Err(format!("{} isn't a folder only you can open", folder.display())),
    }
}

fn short_dir() -> PathBuf {
    PathBuf::from(format!("/tmp/kanna-{}", unsafe { libc::getuid() }))
}

pub fn server_args(args: &[String], listen: &str, supplied: bool) -> Vec<String> {
    let mut server = vec!["app-server".to_string()];
    if unprompted(args) {
        server.extend(UNPROMPTED_CONFIG.map(String::from));
    }
    if supplied {
        server.extend(EPHEMERAL.map(String::from));
    }
    for pair in args.windows(2).filter(|pair| pair[0] == "-c" || pair[0] == "--config") {
        server.extend(["-c".to_string(), pair[1].clone()]);
    }
    server.extend(["--listen".to_string(), listen.to_string()]);
    server
}

pub fn tui_args(args: &[String], listen: &str) -> Vec<String> {
    let mut tui: Vec<String> = Vec::new();
    if unprompted(args) && !resuming(args) {
        tui.extend(UNPROMPTED_CONFIG.map(String::from));
    }
    tui.extend(args.iter().filter(|a| !UNPROMPTED.contains(&a.as_str()) && *a != "--no-daemon").cloned());
    tui.extend(["--remote".to_string(), listen.to_string()]);
    tui
}

fn unprompted(args: &[String]) -> bool {
    args.iter().any(|a| UNPROMPTED.contains(&a.as_str()))
}

fn resuming(args: &[String]) -> bool {
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-c" | "--config" => {
                args.next();
            }
            flag if flag.starts_with('-') => {}
            command => return command == "resume",
        }
    }
    false
}

pub fn run(dir: &Path, program: &str, args: &[String]) -> i32 {
    let children = Children::stopped_with_us();
    let socket = socket(dir, std::process::id());
    let folder = socket.parent().unwrap_or(dir).to_path_buf();
    if let Err(why) = private(&folder) {
        return alone(&children, program, args, &why);
    }
    sweep(&folder);
    let listen = format!("unix://{}", socket.display());
    let daemon = accounts::daemon_socket(dir);
    let supplied = supplied(dir, &daemon, program, args, accounts::OWN_LOGIN_WAIT, || Accounts::open(dir, accounts::secrets(dir), Box::<accounts::CodexRefresher>::default()));
    let server = children.spawn(Command::new(program).args(server_args(args, &listen, supplied.is_some())).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()));
    let mut server = match server {
        Ok(server) => server,
        Err(error) => return alone(&children, program, args, &format!("couldn't start {program} app-server: {error}")),
    };
    let deadline = Instant::now() + STARTUP;
    while !socket.exists() {
        if Instant::now() > deadline || matches!(server.try_wait(), Ok(Some(_))) {
            let _ = server.kill();
            let _ = server.wait();
            return alone(&children, program, args, &format!("{program} app-server didn't open {}", socket.display()));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    if let Some(supplied) = supplied {
        if let Err(why) = sign_in(&socket, supplied, daemon) {
            eprintln!("kanna: Codex couldn't use your account ({why}): sign in here, or with kanna accounts sign-in codex");
        }
    }
    let status = children.spawn(Command::new(program).args(tui_args(args, &listen))).and_then(|mut tui| tui.wait());
    let _ = server.kill();
    let _ = server.wait();
    let _ = std::fs::remove_file(&socket);
    match status {
        Ok(status) => status.code().unwrap_or(1),
        Err(error) => {
            eprintln!("kanna: couldn't run {program}: {error}");
            127
        }
    }
}

enum Supplied {
    ApiKey(String),
    Tokens { account: String, tokens: Value },
}

pub fn signed_in(program: &str, args: &[String], wait: Duration) -> bool {
    let mut status = vec!["login".to_string(), "status".to_string()];
    for pair in args.windows(2).filter(|pair| pair[0] == "-c" || pair[0] == "--config") {
        status.extend(["-c".to_string(), pair[1].clone()]);
    }
    accounts::status_of(program, &status, wait).is_some_and(|(success, _)| success)
}

fn supplied(dir: &Path, daemon: &Path, program: &str, args: &[String], wait: Duration, accounts: impl FnOnce() -> Accounts) -> Option<Supplied> {
    if signed_in(program, args, wait) {
        return None;
    }
    let credential = match accounts().credential("codex") {
        Ok(credential) => credential?,
        Err(why) => {
            accounts::started_without(dir, "codex", &why);
            return None;
        }
    };
    match credential {
        Credential::CodexApiKey(key) => Some(Supplied::ApiKey(key)),
        Credential::CodexHolder { account, .. } => match accounts::ask_daemon(daemon, json!({ "action": "token", "account": account })) {
            Ok(reply) => Some(Supplied::Tokens { account, tokens: reply["tokens"].clone() }),
            Err(why) => {
                accounts::started_without(dir, "codex", &format!("couldn't get your Codex account's token: {why}"));
                None
            }
        },
        Credential::Env(..) => None,
    }
}

fn sign_in(socket: &Path, supplied: Supplied, daemon: PathBuf) -> Result<(), String> {
    let mut rpc = Rpc::open(socket, Some(STARTUP), Some(json!({ "experimentalApi": true })))?;
    match supplied {
        Supplied::ApiKey(key) => rpc.call("account/login/start", json!({ "type": "apiKey", "apiKey": key })).map(|_| ()),
        Supplied::Tokens { account, tokens } => {
            let mut login = tokens.clone();
            login["type"] = json!("chatgptAuthTokens");
            rpc.call("account/login/start", login)?;
            rpc.wait_forever();
            let current = tokens["accessToken"].as_str().unwrap_or_default().to_string();
            let _ = std::thread::Builder::new().name("kanna.codex-renewals".into()).spawn(move || renew(rpc, &account, current, &daemon));
            Ok(())
        }
    }
}

fn renew(mut rpc: Rpc, account: &str, mut current: String, daemon: &Path) {
    while let Ok(text) = rpc.receive() {
        let Ok(message) = serde_json::from_str::<Value>(&text) else { continue };
        if message["method"] != "account/chatgptAuthTokens/refresh" || message.get("id").is_none() {
            continue;
        }
        let reply = match accounts::ask_daemon(daemon, json!({ "action": "token", "account": account, "previous": current })) {
            Ok(reply) => {
                current = reply["tokens"]["accessToken"].as_str().unwrap_or_default().to_string();
                json!({ "jsonrpc": "2.0", "id": message["id"], "result": reply["tokens"] })
            }
            Err(why) => json!({ "jsonrpc": "2.0", "id": message["id"], "error": { "code": -32000, "message": why } }),
        };
        if rpc.send(&reply).is_err() {
            break;
        }
    }
}

fn alone(children: &Children, program: &str, args: &[String], why: &str) -> i32 {
    eprintln!("kanna: {why}, so codex runs on its own and takes no messages");
    let status = children.spawn(Command::new(program).args(args).arg("--no-daemon")).and_then(|mut codex| codex.wait());
    status.ok().and_then(|s| s.code()).unwrap_or(127)
}

struct Children(Arc<Mutex<Vec<i32>>>);

impl Children {
    fn stopped_with_us() -> Children {
        let pids = Arc::new(Mutex::new(Vec::new()));
        let set = unsafe {
            let mut set: libc::sigset_t = std::mem::zeroed();
            libc::sigemptyset(&mut set);
            for signal in [libc::SIGHUP, libc::SIGTERM, libc::SIGINT] {
                libc::signal(signal, libc::SIG_DFL);
                libc::sigaddset(&mut set, signal);
            }
            libc::pthread_sigmask(libc::SIG_BLOCK, &set, std::ptr::null_mut());
            set
        };
        let stopping = pids.clone();
        let _ = std::thread::Builder::new().name("kanna.codex-signals".into()).spawn(move || {
            let mut signal = 0;
            while unsafe { libc::sigwait(&set, &mut signal) } != 0 {
                std::thread::sleep(Duration::from_millis(100));
            }
            let pids = stopping.lock().map(|pids| pids.clone()).unwrap_or_default();
            for &pid in &pids {
                unsafe { libc::kill(pid, libc::SIGTERM) };
            }
            let deadline = Instant::now() + GRACE;
            let running = |pid: i32| unsafe { libc::waitpid(pid, std::ptr::null_mut(), libc::WNOHANG) } == 0;
            while Instant::now() < deadline && pids.iter().any(|&pid| running(pid)) {
                std::thread::sleep(Duration::from_millis(50));
            }
            for &pid in pids.iter().filter(|&&pid| running(pid)) {
                unsafe { libc::kill(pid, libc::SIGKILL) };
            }
            unsafe { libc::_exit(128 + signal) };
        });
        Children(pids)
    }

    fn spawn(&self, command: &mut Command) -> std::io::Result<Child> {
        let mut pids = self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let child = command.spawn()?;
        pids.push(child.id() as i32);
        Ok(child)
    }
}

fn sweep(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(pid) = name.strip_prefix("codex-").and_then(|n| n.strip_suffix(".sock")).and_then(|n| n.parse::<i32>().ok()) else { continue };
        if unsafe { libc::kill(pid, 0) } != 0 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_permissions_go_to_the_server_and_the_tui_attaches_to_it() {
        let args = |line: &str| line.split(' ').map(String::from).collect::<Vec<_>>();
        let listen = "unix:///s/codex-7.sock";
        assert_eq!(server_args(&args("--yolo resume 019f"), listen, false), args("app-server -c approval_policy=\"never\" -c sandbox_mode=\"danger-full-access\" --listen unix:///s/codex-7.sock"));
        assert_eq!(tui_args(&args("--yolo resume 019f"), listen), args("resume 019f --remote unix:///s/codex-7.sock"), "a remote resume refuses permission flags");
        assert_eq!(server_args(&args("-a on-request"), listen, false), args("app-server --listen unix:///s/codex-7.sock"), "a codex that asks keeps asking");
        assert_eq!(server_args(&args("--yolo -c model_auto_compact_token_limit=300000 hi"), listen, false), args("app-server -c approval_policy=\"never\" -c sandbox_mode=\"danger-full-access\" -c model_auto_compact_token_limit=300000 --listen unix:///s/codex-7.sock"), "the app-server compacts, so it gets the settings");
        assert_eq!(server_args(&args("--yolo hi"), listen, true), args("app-server -c approval_policy=\"never\" -c sandbox_mode=\"danger-full-access\" -c cli_auth_credentials_store=\"ephemeral\" --listen unix:///s/codex-7.sock"), "a supplied account stays in the server's memory, never in your auth.json");
        assert_eq!(tui_args(&args("-a on-request --no-daemon"), listen), args("-a on-request --remote unix:///s/codex-7.sock"));
    }

    #[test]
    fn a_new_session_gets_its_permissions_from_the_tui_and_a_resumed_one_keeps_its_own() {
        let args = |line: &str| line.split(' ').map(String::from).collect::<Vec<_>>();
        let listen = "unix:///s/codex-7.sock";
        assert_eq!(tui_args(&args("--yolo hi"), listen), args("-c approval_policy=\"never\" -c sandbox_mode=\"danger-full-access\" hi --remote unix:///s/codex-7.sock"), "the TUI starts the thread with its own config, a trusted folder's on-request and workspace-write");
        assert_eq!(tui_args(&args("--yolo -c model_auto_compact_token_limit=300000 hi"), listen), args("-c approval_policy=\"never\" -c sandbox_mode=\"danger-full-access\" -c model_auto_compact_token_limit=300000 hi --remote unix:///s/codex-7.sock"));
        assert_eq!(tui_args(&args("--yolo --no-daemon resume --last"), listen), args("resume --last --remote unix:///s/codex-7.sock"), "a remote resume refuses permission overrides");
        assert_eq!(tui_args(&args("--yolo -c model_auto_compact_token_limit=300000 resume 019f"), listen), args("-c model_auto_compact_token_limit=300000 resume 019f --remote unix:///s/codex-7.sock"));
        assert_eq!(tui_args(&args("--yolo -c resume=x resume"), listen), args("-c resume=x resume --remote unix:///s/codex-7.sock"));
        assert_eq!(tui_args(&args("-a on-request hi"), listen), args("-a on-request hi --remote unix:///s/codex-7.sock"), "a codex that asks keeps asking");
    }

    #[test]
    fn codex_signed_in_on_this_machine_keeps_its_own_login_and_reads_no_secret() {
        use crate::accounts::tests::{status_program, Counting};
        use crate::accounts::{Files, Kind, SECRETS};
        use std::sync::atomic::{AtomicUsize, Ordering};
        let mac = std::env::temp_dir().join(format!("kanna-codex-own-login-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&mac);
        std::fs::create_dir_all(&mac).unwrap();
        let open = |reads: Arc<AtomicUsize>| Accounts::open(&mac, Arc::new(Counting(Files::new(mac.join(SECRETS)), reads)), Box::<accounts::CodexRefresher>::default());
        open(Arc::default()).add(Kind::CodexApiKey, "sk-proj-shared", None, None, "mac-key").unwrap();
        let args = ["--yolo".to_string(), "-c".to_string(), "model=\"gpt\"".to_string()];
        let cases = [
            ("signed-in", r#"[ "$*" = 'login status -c model="gpt"' ] || exit 2; echo 'Logged in using ChatGPT'"#, false),
            ("api-key", "echo 'API key configured - ***'", false),
            ("signed-out", "echo 'Not logged in'; exit 1", true),
            ("broken", "echo 'Error checking login status: expected value at line 1 column 1' >&2; exit 1", true),
            ("hung", "sleep 10", true),
        ];
        for (name, body, falls_back) in cases {
            let program = status_program(&mac, name, body);
            let reads = Arc::new(AtomicUsize::new(0));
            let started = Instant::now();
            let got = supplied(&mac, &mac.join("no.sock"), &program, &args, Duration::from_millis(500), || open(reads.clone()));
            assert!(started.elapsed() < Duration::from_secs(3), "{name}: the status check is bounded");
            match falls_back {
                false => {
                    assert!(got.is_none(), "{name}: the app-server keeps this machine's login");
                    assert_eq!(reads.load(Ordering::SeqCst), 0, "{name}: no secret read");
                }
                true => {
                    assert!(matches!(got, Some(Supplied::ApiKey(ref key)) if key == "sk-proj-shared"), "{name}: the shared account signs it in");
                    assert_eq!(reads.load(Ordering::SeqCst), 1, "{name}");
                }
            }
        }
        let _ = std::fs::remove_dir_all(&mac);
    }

    #[test]
    fn a_socket_path_too_long_for_unix_sockets_moves_to_a_short_folder() {
        assert_eq!(socket(Path::new("/Users/u/Library/Application Support/kanna"), 7), PathBuf::from("/Users/u/Library/Application Support/kanna/codex/codex-7.sock"));
        let long = Path::new("/private/tmp").join("x".repeat(90));
        assert_eq!(socket(&long, 7), short_dir().join("codex-7.sock"));
    }

    #[test]
    fn the_socket_folder_is_only_yours_or_codex_runs_without_one() {
        use std::os::unix::fs::PermissionsExt;
        let root = std::env::temp_dir().join(format!("kanna-codex-private-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(private(&root.join("codex")), Ok(()), "made owner-only");
        assert_eq!(std::fs::metadata(root.join("codex")).unwrap().permissions().mode() & 0o777, 0o700);
        std::fs::create_dir_all(root.join("open")).unwrap();
        std::fs::set_permissions(root.join("open"), std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(private(&root.join("open")), Ok(()), "your own folder that others can open is made owner-only");
        assert_eq!(std::fs::metadata(root.join("open")).unwrap().permissions().mode() & 0o777, 0o700);
        std::os::unix::fs::symlink(root.join("codex"), root.join("link")).unwrap();
        assert!(private(&root.join("link")).is_err(), "a symlink someone could point elsewhere");
        let _ = std::fs::remove_dir_all(&root);
    }
}
