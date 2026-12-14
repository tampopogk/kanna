use kanna_mux::json::{json, string, Map, Value};
use kanna_mux::{CoreHandle, KmuxError, Responder};
use kanna_net::Failure;
use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const COMMAND: &str = "cloud";
const REPORT_EVERY: Duration = Duration::from_secs(60);
const MAX_ADDRS: usize = 32;

pub type Done = Box<dyn FnOnce(Result<Value, Failure>) + Send>;
pub type Call = Box<dyn Fn(&str, &'static str, String, Option<Value>, Option<Value>, Done)>;
pub type Whereabouts = Box<dyn Fn() -> Option<Value>>;
pub type Located = Box<dyn Fn() -> Option<String>>;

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

fn failed(failure: Failure) -> String {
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

impl Link {
    pub fn new(url: Located, call: Call, whereabouts: Whereabouts) -> Rc<Link> {
        Rc::new(Link { url, call, whereabouts, known: Arc::new(Mutex::new(Joined::Unknown)), reported: Cell::new(None), reporting: Arc::default() })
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
        (self.call)(&url, "POST", "/v1/where".into(), Some(json!({ "relay": relay, "addrs": addrs })), None, Box::new(move |reply| {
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
                let mut body = json!({ "key": here["key"], "name": here["name"], "kind": kind() });
                if args["app"] == true {
                    body["app"] = json!(true);
                }
                (self.call)(&url, "POST", "/v1/link".into(), Some(body), None, Box::new(move |reply| {
                    if reply.as_ref().is_err_and(|f| f.code == "joined") {
                        set(&known, Joined::Yes);
                    }
                    responder.reply(reply.map(object).map_err(error));
                }));
            }
            "poll" => {
                (self.call)(&url, "POST", "/v1/link/poll".into(), Some(json!({})), None, Box::new(move |reply| {
                    if reply.as_ref().is_ok_and(|r| r["status"] == "joined") {
                        set(&known, Joined::Yes);
                    }
                    responder.reply(reply.map(object).map_err(error));
                }));
                self.reported.set(None);
            }
            "finish" => {
                let Some(proof) = string(&args, "proof").map(String::from) else { return responder.reply(Err(KmuxError::new("bad_request", "finish needs the proof the sign-in page gave"))) };
                (self.call)(&url, "POST", "/v1/link/finish".into(), Some(json!({ "proof": proof })), None, Box::new(move |reply| {
                    if reply.as_ref().is_ok_and(|r| r["status"] == "joined") {
                        set(&known, Joined::Yes);
                    }
                    responder.reply(reply.map(object).map_err(error));
                }));
                self.reported.set(None);
            }
            "status" => {
                let service = url.clone();
                (self.call)(&url, "GET", "/v1/account".into(), None, None, Box::new(move |reply| {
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
                let Some(here) = (self.whereabouts)() else { return responder.reply(Err(KmuxError::new("unavailable", "this daemon has no endpoint"))) };
                let me = here["key"].as_str().unwrap_or_default().to_string();
                (self.call)(&url, "DELETE", format!("/v1/devices/{me}"), None, None, Box::new(move |reply| {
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
            "passkey_new" => {
                let Some(here) = (self.whereabouts)() else { return responder.reply(Err(KmuxError::new("unavailable", "this daemon has no endpoint"))) };
                (self.call)(&url, "POST", "/v1/passkey/new".into(), Some(json!({ "key": here["key"], "app": true })), None, Box::new(move |reply| responder.reply(reply.map(object).map_err(error))));
            }
            "passkey_add" => {
                let (Some(account), Some(r), Some(client), Some(attestation)) = (string(&args, "account"), string(&args, "r"), string(&args, "clientDataJSON"), string(&args, "attestationObject")) else {
                    return responder.reply(Err(KmuxError::new("bad_request", "passkey_add needs the account and the passkey the page made")));
                };
                let name = string(&args, "name").unwrap_or("Passkey");
                let body = json!({ "r": r, "clientDataJSON": client, "attestationObject": attestation, "name": name });
                (self.call)(&url, "POST", "/v1/passkey/add".into(), Some(body), Some(json!({ "account": account })), Box::new(move |reply| responder.reply(reply.map(object).map_err(error))));
            }
            "passkey_remove" => {
                let (Some(account), Some(credential)) = (string(&args, "account"), string(&args, "credential")) else {
                    return responder.reply(Err(KmuxError::new("bad_request", "passkey_remove needs the account and the passkey")));
                };
                let sign = json!({ "account": account, "removed": credential });
                (self.call)(&url, "POST", "/v1/passkey/remove".into(), Some(json!({ "credential": credential })), Some(sign), Box::new(move |reply| responder.reply(reply.map(object).map_err(error))));
            }
            other => responder.reply(Err(KmuxError::new("bad_request", format!("unknown cloud action \"{other}\" (status, join, poll, finish, leave, passkey_new, passkey_add or passkey_remove)")))),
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
