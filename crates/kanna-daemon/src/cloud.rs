use kanna_mux::json::{json, string, Map, Value};
use kanna_mux::{CoreHandle, KmuxError, Responder};
use kanna_net::cloud::Pin;
use kanna_net::Failure;
use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const COMMAND: &str = "cloud";
pub const ASK_WAIT: Duration = Duration::from_secs(30);
pub const MAKE_WAIT: Duration = Duration::from_secs(8 * 60);
const REPORT_EVERY: Duration = Duration::from_secs(60);
const MAX_ADDRS: usize = 32;

pub type Done = Box<dyn FnOnce(Result<Value, Failure>) + Send>;
pub type Call = Box<dyn Fn(&str, &'static str, String, Option<Value>, Done)>;
pub type Whereabouts = Box<dyn Fn() -> Option<Value>>;
pub type Located = Box<dyn Fn() -> Option<String>>;
pub type Busy = Box<dyn Fn() -> Vec<String>>;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Joined {
    Unknown,
    No,
    Yes,
}

type Known = Arc<Mutex<Joined>>;

pub struct Link {
    url: Located,
    call: Call,
    whereabouts: Whereabouts,
    known: Known,
    reported: Cell<Option<Instant>>,
    reporting: Arc<Mutex<bool>>,
    pub busy: RefCell<Option<Busy>>,
}

pub fn service_url(built: &str, dev: bool, own_config: &Path) -> Option<String> {
    if dev {
        let configured = std::fs::read_to_string(own_config).ok().and_then(|text| serde_json::from_str::<Value>(&text).ok()).and_then(|config| config["cloud"]["service"].as_str().and_then(kanna_net::worker::base));
        if configured.is_some() {
            return configured;
        }
    }
    kanna_net::worker::base(built)
}

pub fn failed(failure: Failure) -> String {
    format!("{} [{}]", failure.message, failure.code)
}

fn error(failure: Failure) -> KmuxError {
    KmuxError::new(&failure.code, failure.message)
}

fn object(value: Value) -> Map {
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

fn set(known: &Known, joined: Joined) {
    *known.lock().unwrap_or_else(|p| p.into_inner()) = joined;
}

fn kind() -> &'static str {
    if cfg!(target_os = "macos") { "mac" } else { "linux" }
}

fn no_vms() -> Failure {
    Failure::new("no_cloud_vms", "Cloud tasks come back with Kanna Cloud's VMs; for now Kanna Cloud only signs your machines in")
}

impl Link {
    pub fn new(url: Located, call: Call, whereabouts: Whereabouts) -> Rc<Link> {
        Rc::new(Link { url, call, whereabouts, known: Arc::new(Mutex::new(Joined::Unknown)), reported: Cell::new(None), reporting: Arc::default(), busy: RefCell::default() })
    }

    pub fn vms(&self) -> Option<Pin> {
        None
    }

    pub fn ask_vms(&self, _request: Value, _wait: Duration, done: Done) {
        done(Err(no_vms()))
    }

    fn joined(&self) -> Joined {
        *self.known.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn located(&self) -> Result<String, KmuxError> {
        (self.url)().ok_or_else(|| KmuxError::new("no_cloud", "this build of Kanna names no Kanna Cloud service"))
    }

    pub fn install(self: &Rc<Self>, core: &CoreHandle) {
        let link = self.clone();
        core.add_command(COMMAND, Rc::new(move |args, responder| link.local(args, responder)));
    }

    pub fn report(&self) {
        let Some(url) = (self.url)() else { return };
        if self.joined() == Joined::No || self.reported.get().is_some_and(|at| at.elapsed() < REPORT_EVERY) {
            return;
        }
        let Some(here) = (self.whereabouts)() else { return };
        {
            let mut busy = self.reporting.lock().unwrap_or_else(|p| p.into_inner());
            if *busy {
                return;
            }
            *busy = true;
        }
        self.reported.set(Some(Instant::now()));
        let addrs: Vec<Value> = here["addrs"].as_array().into_iter().flatten().take(MAX_ADDRS).cloned().collect();
        let relay = here["relay"].as_str().filter(|r| r.starts_with("https://")).map(String::from);
        let (known, reporting) = (self.known.clone(), self.reporting.clone());
        (self.call)(&url, "POST", "/v1/where".into(), Some(json!({ "relay": relay, "addrs": addrs })), Box::new(move |reply| {
            *reporting.lock().unwrap_or_else(|p| p.into_inner()) = false;
            match reply {
                Ok(_) => set(&known, Joined::Yes),
                Err(failure) if failure.code == "signed_out" => set(&known, Joined::No),
                Err(failure) => log!("kanna-daemon: couldn't tell Kanna Cloud where this machine is: {}", failed(failure)),
            }
        }));
    }

    fn local(&self, args: Value, responder: Responder) {
        let url = match self.located() {
            Ok(url) => url,
            Err(error) => return responder.reply(Err(error)),
        };
        let known = self.known.clone();
        match string(&args, "action").unwrap_or("status") {
            "join" => {
                let Some(here) = (self.whereabouts)() else { return responder.reply(Err(KmuxError::new("unavailable", "this daemon has no endpoint"))) };
                let body = json!({ "key": here["key"], "name": here["name"], "kind": kind() });
                (self.call)(&url, "POST", "/v1/link".into(), Some(body), Box::new(move |reply| {
                    if reply.as_ref().is_err_and(|f| f.code == "joined") {
                        set(&known, Joined::Yes);
                    }
                    responder.reply(reply.map(object).map_err(error));
                }));
            }
            "poll" => {
                (self.call)(&url, "POST", "/v1/link/poll".into(), Some(json!({})), Box::new(move |reply| {
                    if reply.as_ref().is_ok_and(|r| r["status"] == "joined") {
                        set(&known, Joined::Yes);
                    }
                    responder.reply(reply.map(object).map_err(error));
                }));
                self.reported.set(None);
            }
            "status" => {
                let service = url.clone();
                (self.call)(&url, "GET", "/v1/account".into(), None, Box::new(move |reply| {
                    let mut shown = match reply {
                        Ok(account) => {
                            set(&known, Joined::Yes);
                            let mut shown = object(account);
                            shown.insert("joined".into(), json!(true));
                            shown
                        }
                        Err(failure) if failure.code == "signed_out" => {
                            set(&known, Joined::No);
                            Map::from_iter([("joined".to_string(), json!(false))])
                        }
                        Err(failure) => Map::from_iter([("unreachable".to_string(), json!(failure.message))]),
                    };
                    shown.insert("service".into(), json!(service));
                    responder.reply(Ok(shown));
                }));
            }
            "leave" => {
                let busy = self.busy.borrow().as_ref().map(|busy| busy()).unwrap_or_default();
                if !busy.is_empty() {
                    return responder.reply(Err(KmuxError::new("busy", format!("{} still on the cloud from this machine: finish {} first", busy.join(", "), if busy.len() == 1 { "it" } else { "them" }))));
                }
                let Some(here) = (self.whereabouts)() else { return responder.reply(Err(KmuxError::new("unavailable", "this daemon has no endpoint"))) };
                let me = here["key"].as_str().unwrap_or_default().to_string();
                (self.call)(&url, "DELETE", format!("/v1/devices/{me}"), None, Box::new(move |reply| {
                    let left = match reply {
                        Ok(_) => Ok(()),
                        Err(failure) if failure.code == "signed_out" => Ok(()),
                        Err(failure) => Err(error(failure)),
                    };
                    if left.is_ok() {
                        set(&known, Joined::No);
                    }
                    responder.reply(left.map(|()| Map::from_iter([("left".to_string(), json!(true))])));
                }));
            }
            other => responder.reply(Err(KmuxError::new("bad_request", format!("unknown cloud action \"{other}\" (status, join, poll or leave)")))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_dev_build_takes_the_service_from_your_own_config() {
        let dir = std::env::temp_dir().join(format!("kanna-cloud-url-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let config = dir.join("config.json");
        std::fs::write(&config, json!({ "cloud": { "service": "http://127.0.0.1:8790" } }).to_string()).unwrap();
        let built = "https://cloud-staging.kanna.build";
        assert_eq!(service_url(built, true, &config).as_deref(), Some("http://127.0.0.1:8790"));
        assert_eq!(service_url(built, false, &config).as_deref(), Some(built), "staging and production keep their URL");
        assert_eq!(service_url("", false, &config), None);
        std::fs::write(&config, json!({ "cloud": { "service": "http://cloud.example" } }).to_string()).unwrap();
        assert_eq!(service_url(built, true, &config).as_deref(), Some(built), "plain HTTP only to a Worker on this machine");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
