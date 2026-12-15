use kanna_mux::json::{json, string, Map, Value};
use kanna_mux::{CoreHandle, KmuxError, Responder};
use kanna_net::Failure;
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::Path;
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const COMMAND: &str = "cloud";
const REPORT_EVERY: Duration = Duration::from_secs(60);
const MAX_ADDRS: usize = 32;
const NUDGE_GAP: Duration = Duration::from_secs(3);

static NUDGED: AtomicBool = AtomicBool::new(false);

pub fn nudged() {
    NUDGED.store(true, Ordering::Relaxed);
}

pub type Done = Box<dyn FnOnce(Result<Value, Failure>) + Send>;
pub type Call = Box<dyn Fn(&str, &'static str, String, Option<Value>, Done)>;
pub type Whereabouts = Box<dyn Fn() -> Option<Value>>;
pub type Located = Box<dyn Fn() -> Option<String>>;
pub type Machines = Option<Weak<crate::machines::Machines>>;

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
    machines: Machines,
    dev: bool,
    apps: RefCell<BTreeMap<String, Value>>,
    refused: Arc<Mutex<Vec<Value>>>,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

pub fn annotate(reply: &Value, account: &kanna_net::cloud::Account, me: &str, name: &dyn Fn(&str) -> Option<String>) -> Value {
    let mut shown = reply.clone();
    let mark = |device: &mut Value| {
        let key = device["key"].as_str().unwrap_or_default().to_string();
        if key == me || account.device(&key).is_some() {
            device["checked"] = json!(true);
            if let Some(called) = name(&key) {
                device["machine"] = json!(called);
            }
        } else if let Some((_, why)) = account.unchecked.get(&key) {
            device["checked"] = json!(false);
            device["why"] = json!(why);
        } else if account.removed.contains_key(&key) {
            device["checked"] = json!(false);
            device["why"] = json!("removed from the account by one of your devices");
        }
        if let Some(fields) = device.as_object_mut() {
            fields.remove("proof");
        }
    };
    for device in shown["devices"].as_array_mut().into_iter().flatten() {
        mark(device);
    }
    if shown["me"].is_object() {
        mark(&mut shown["me"]);
    }
    if let Some(fields) = shown.as_object_mut() {
        fields.remove("removals");
    }
    shown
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

fn challenged(mut begun: Value, key: &str) -> Result<Value, Failure> {
    let bytes = |field: &str, text: Option<&str>| text.and_then(kanna_net::unhex).filter(|b| b.len() == 32).ok_or_else(|| Failure::new("bad_reply", format!("Kanna Cloud's passkey challenge has no {field}")));
    let (k, r) = (bytes("key", Some(key))?, bytes("random value", begun["r"].as_str())?);
    let at = begun["at"].as_u64().ok_or_else(|| Failure::new("bad_reply", "Kanna Cloud's passkey challenge has no time"))?;
    if begun["phone"] == true {
        return Err(Failure::new("bad_reply", "Kanna Cloud's passkey challenge is for a phone"));
    }
    begun["challenge"] = json!(kanna_net::cloud_proof::challenge(&k, &r, false, at));
    Ok(begun)
}

fn kind() -> &'static str {
    if cfg!(target_os = "macos") { "mac" } else { "linux" }
}

impl Link {
    pub fn new(url: Located, call: Call, whereabouts: Whereabouts, machines: Machines, dev: bool) -> Rc<Link> {
        Rc::new(Link { url, call, whereabouts, known: Arc::new(Mutex::new(Joined::Unknown)), reported: Cell::new(None), reporting: Arc::default(), machines, dev, apps: RefCell::default(), refused: Arc::default() })
    }

    fn vouched(&self, url: &str, sign: Value, mut body: Value) -> Result<Value, Failure> {
        let machines = self.machines().ok_or_else(|| Failure::new("unavailable", "this daemon has no endpoint"))?;
        machines.cloud_vouch(url, &sign, &mut body)?;
        Ok(body)
    }

    fn machines(&self) -> Option<Rc<crate::machines::Machines>> {
        self.machines.as_ref().and_then(Weak::upgrade)
    }

    fn testing(&self, url: &str) -> bool {
        self.dev && url.starts_with("http://")
    }

    fn ask(&self, url: &str, method: &'static str, path: &str, body: Option<Value>, done: Done) {
        match self.machines() {
            Some(machines) => machines.cloud_ask(url.to_string(), method, path.to_string(), body, self.testing(url), done),
            None => (self.call)(url, method, path.to_string(), body, done),
        }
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

    fn take_app(&self, claim: &Value, now: u64) -> Result<usize, Failure> {
        let here = (self.whereabouts)().ok_or_else(|| Failure::new("unavailable", "this daemon has no endpoint"))?;
        let (key, time) = kanna_net::app_claim::check(claim, here["key"].as_str().unwrap_or_default())?;
        if time > now + 120 || time + kanna_net::app_claim::DAYS * 86400 <= now {
            return Err(Failure::new("app_clock", "the app's claim isn't dated now: check the clock"));
        }
        let mut apps = self.apps.borrow_mut();
        if apps.get(&key).is_some_and(|held| held["time"].as_u64() >= Some(time)) {
            return Ok(apps.len());
        }
        if !apps.contains_key(&key) && apps.len() >= kanna_net::app_claim::MAX {
            let oldest = apps.iter().min_by_key(|(_, held)| held["time"].as_u64()).map(|(key, _)| key.clone());
            oldest.and_then(|key| apps.remove(&key));
        }
        apps.insert(key, claim.clone());
        self.reported.set(None);
        Ok(apps.len())
    }

    fn apps(&self, now: u64) -> Vec<Value> {
        let mut apps = self.apps.borrow_mut();
        apps.retain(|_, held| held["time"].as_u64().is_some_and(|time| time + kanna_net::app_claim::DAYS * 86400 > now));
        apps.values().cloned().collect()
    }

    pub fn report(&self) {
        let Some(url) = (self.url)() else { return };
        let nudged = NUDGED.load(Ordering::Relaxed) && self.joined() != Joined::No && self.reported.get().is_none_or(|at| at.elapsed() >= NUDGE_GAP);
        if !nudged && (self.joined() == Joined::No || self.reported.get().is_some_and(|at| at.elapsed() < REPORT_EVERY)) {
            return;
        }
        NUDGED.store(false, Ordering::Relaxed);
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
        let (known, reporting, refused) = (self.known.clone(), self.reporting.clone(), self.refused.clone());
        self.ask(&url, "POST", "/v1/where", Some(json!({ "relay": relay, "addrs": addrs, "apps": self.apps(now()) })), Box::new(move |reply| {
            *reporting.lock().unwrap_or_else(|p| p.into_inner()) = false;
            match reply {
                Ok(reply) => {
                    set(&known, Joined::Yes);
                    let now = reply["apps_refused"].as_array().cloned().unwrap_or_default();
                    let mut before = refused.lock().unwrap_or_else(|p| p.into_inner());
                    if *before != now {
                        for app in &now {
                            log!("kanna-daemon: Kanna Cloud won't let the app {} onto Kanna's relay: {} [{}]", app["key"].as_str().unwrap_or("?"), app["message"].as_str().unwrap_or_default(), app["error"].as_str().unwrap_or("failed"));
                        }
                        *before = now;
                    }
                }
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
                    if args["callback"] == "https" {
                        body["callback"] = json!("https");
                    }
                }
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
            "cancel" => {
                (self.call)(&url, "POST", "/v1/link/cancel".into(), Some(json!({})), Box::new(move |reply| {
                    if reply.as_ref().is_ok_and(|r| r["status"] == "joined") {
                        set(&known, Joined::Yes);
                    }
                    responder.reply(reply.map(object).map_err(error));
                }));
                self.reported.set(None);
            }
            "finish" => {
                let Some(proof) = string(&args, "proof").map(String::from) else { return responder.reply(Err(KmuxError::new("bad_request", "finish needs the proof the sign-in page gave"))) };
                (self.call)(&url, "POST", "/v1/link/finish".into(), Some(json!({ "proof": proof })), Box::new(move |reply| {
                    if reply.as_ref().is_ok_and(|r| r["status"] == "joined") {
                        set(&known, Joined::Yes);
                    }
                    responder.reply(reply.map(object).map_err(error));
                }));
                self.reported.set(None);
            }
            "app" => responder.reply(self.take_app(&args["claim"], now()).map(|held| Map::from_iter([("held".to_string(), json!(held))])).map_err(error)),
            "status" => {
                let service = url.clone();
                let refused = self.refused.lock().unwrap_or_else(|p| p.into_inner()).clone();
                self.ask(&url, "GET", "/v1/account", None, Box::new(move |reply| {
                    let mut shown = match reply {
                        Ok(account) => {
                            set(&known, Joined::Yes);
                            let mut shown = object(account);
                            shown.insert("joined".into(), json!(true));
                            if !refused.is_empty() {
                                shown.insert("apps_refused".into(), json!(refused));
                            }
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
            "remove" => {
                let Some(machines) = self.machines() else { return responder.reply(Err(KmuxError::new("unavailable", "this daemon has no endpoint"))) };
                let Some(host) = string(&args, "host").map(String::from) else { return responder.reply(Err(KmuxError::new("bad_request", "remove needs the device to remove"))) };
                let (key, name, removal) = match machines.cloud_remove(&host) {
                    Ok(removed) => removed,
                    Err(failure) => return responder.reply(Err(error(failure))),
                };
                let nudge = machines.cloud_nudger(Some(key.clone()));
                (self.call)(&url, "DELETE", format!("/v1/devices/{key}"), Some(json!({ "removal": removal })), Box::new(move |reply| {
                    nudge();
                    let told = match reply {
                        Ok(_) => true,
                        Err(failure) if failure.code == "no_device" => true,
                        Err(failure) => {
                            log!("kanna-daemon: couldn't tell Kanna Cloud {name} is removed: {}", failed(failure));
                            false
                        }
                    };
                    responder.reply(Ok(Map::from_iter([("removed".to_string(), json!(name)), ("key".to_string(), json!(key)), ("told".to_string(), json!(told))])));
                }));
                self.reported.set(None);
            }
            "leave" => {
                let Some(here) = (self.whereabouts)() else { return responder.reply(Err(KmuxError::new("unavailable", "this daemon has no endpoint"))) };
                let me = here["key"].as_str().unwrap_or_default().to_string();
                let nudge = self.machines().map(|machines| {
                    let nudge = machines.cloud_nudger(None);
                    machines.cloud_clear();
                    nudge
                });
                (self.call)(&url, "DELETE", format!("/v1/devices/{me}"), None, Box::new(move |reply| {
                    if let Some(nudge) = nudge {
                        nudge();
                    }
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
            "passkey_begin" => {
                let Some(here) = (self.whereabouts)() else { return responder.reply(Err(KmuxError::new("unavailable", "this daemon has no endpoint"))) };
                let key = here["key"].as_str().unwrap_or_default().to_string();
                let body = json!({ "key": key, "name": here["name"], "kind": kind() });
                (self.call)(&url, "POST", "/v1/passkey/begin".into(), Some(body), Box::new(move |reply| responder.reply(reply.and_then(|begun| challenged(begun, &key)).map(object).map_err(error))));
            }
            "passkey_finish" => {
                let fields = ["r", "credential", "clientDataJSON", "authenticatorData", "signature"];
                if fields.iter().any(|field| string(&args, field).is_none()) {
                    return responder.reply(Err(KmuxError::new("bad_request", "passkey_finish needs the passkey's signature over this machine's key")));
                }
                let Some(here) = (self.whereabouts)() else { return responder.reply(Err(KmuxError::new("unavailable", "this daemon has no endpoint"))) };
                let mut body = json!({ "key": here["key"], "name": here["name"], "kind": kind(), "userHandle": string(&args, "userHandle").unwrap_or_default() });
                for field in fields {
                    body[field] = args[field].clone();
                }
                (self.call)(&url, "POST", "/v1/passkey/finish".into(), Some(body), Box::new(move |reply| {
                    if reply.is_ok() {
                        set(&known, Joined::Yes);
                    }
                    responder.reply(reply.map(object).map_err(error));
                }));
                self.reported.set(None);
            }
            "passkey_new" => {
                let Some(here) = (self.whereabouts)() else { return responder.reply(Err(KmuxError::new("unavailable", "this daemon has no endpoint"))) };
                let key = here["key"].as_str().unwrap_or_default().to_string();
                let native = args["native"] == true;
                let mut body = json!({ "key": key, "kind": kind() });
                if !native {
                    body["app"] = json!(true);
                    if args["callback"] == "https" {
                        body["callback"] = json!("https");
                    }
                }
                (self.call)(&url, "POST", "/v1/passkey/new".into(), Some(body), Box::new(move |reply| {
                    let reply = if native { reply.and_then(|begun| challenged(begun, &key)) } else { reply };
                    responder.reply(reply.map(object).map_err(error));
                }));
            }
            "passkey_add" => {
                let (Some(r), Some(client), Some(attestation)) = (string(&args, "r"), string(&args, "clientDataJSON"), string(&args, "attestationObject")) else {
                    return responder.reply(Err(KmuxError::new("bad_request", "passkey_add needs the passkey that was made")));
                };
                let name = string(&args, "name").unwrap_or("Passkey");
                if args["made"] == true {
                    let body = json!({ "r": r, "clientDataJSON": client, "attestationObject": attestation, "name": name });
                    return (self.call)(&url, "POST", "/v1/passkey/add".into(), Some(body), Box::new(move |reply| responder.reply(reply.map(object).map_err(error))));
                }
                if !args["link"].is_object() {
                    return responder.reply(Err(KmuxError::new("bad_request", "passkey_add needs the new passkey's signature over this machine's key")));
                }
                let at = args["at"].as_u64().or_else(|| string(&args, "at").and_then(|a| a.parse().ok()));
                let body = json!({ "r": r, "clientDataJSON": client, "attestationObject": attestation, "link": args["link"], "name": name });
                let body = match self.vouched(&url, json!({ "at": at, "phone": false }), body) {
                    Ok(body) => body,
                    Err(failure) => return responder.reply(Err(error(failure))),
                };
                (self.call)(&url, "POST", "/v1/passkey/add".into(), Some(body), Box::new(move |reply| responder.reply(reply.map(object).map_err(error))));
            }
            "passkey_remove" => {
                let (Some(account), Some(credential)) = (string(&args, "account"), string(&args, "credential")) else {
                    return responder.reply(Err(KmuxError::new("bad_request", "passkey_remove needs the account and the passkey")));
                };
                let body = match self.vouched(&url, json!({ "account": account, "removed": credential }), json!({ "credential": credential })) {
                    Ok(body) => body,
                    Err(failure) => return responder.reply(Err(error(failure))),
                };
                (self.call)(&url, "POST", "/v1/passkey/remove".into(), Some(body), Box::new(move |reply| responder.reply(reply.map(object).map_err(error))));
            }
            other => responder.reply(Err(KmuxError::new("bad_request", format!("unknown cloud action \"{other}\" (status, join, poll, cancel, finish, app, remove, leave, passkey_begin, passkey_finish, passkey_new, passkey_add or passkey_remove)")))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Asked = Arc<Mutex<Vec<(String, Value)>>>;

    fn link(device: &str, reply: Value) -> (Rc<Link>, Asked) {
        let asked = Asked::default();
        let (seen, key) = (asked.clone(), device.to_string());
        let call: Call = Box::new(move |_, _, path, body, done| {
            seen.lock().unwrap().push((path, body.unwrap_or_default()));
            done(Ok(reply.clone()));
        });
        (Link::new(Box::new(|| Some("http://127.0.0.1:8790".into())), call, Box::new(move || Some(json!({ "key": key, "name": "studio", "relay": null, "addrs": [] }))), None, false), asked)
    }

    fn secret(seed: u8) -> kanna_net::SecretKey {
        kanna_net::SecretKey::from_bytes(&[seed; 32])
    }

    #[test]
    fn an_apps_key_is_reported_only_with_its_own_signature_for_this_machine() {
        let device = secret(1).public().to_string();
        let (link, asked) = link(&device, json!({ "devices": [] }));
        let (app, at) = (secret(2), now());
        assert_eq!(link.take_app(&json!({ "key": app.public().to_string(), "time": at, "signature": "00".repeat(64) }), at).unwrap_err().code, "app_unproven");
        assert_eq!(link.take_app(&kanna_net::app_claim::sign(&app, &secret(3).public().to_string(), at), at).unwrap_err().code, "app_unproven", "signed for another machine");
        assert_eq!(link.take_app(&kanna_net::app_claim::sign(&app, &device, at + 3600), at).unwrap_err().code, "app_clock");
        assert_eq!(link.take_app(&kanna_net::app_claim::sign(&app, &device, at - 31 * 86400), at).unwrap_err().code, "app_clock");
        link.report();
        assert_eq!(asked.lock().unwrap()[0].1["apps"], json!([]));
        let claim = kanna_net::app_claim::sign(&app, &device, at);
        assert_eq!(link.take_app(&claim, at).unwrap(), 1);
        assert_eq!(link.take_app(&kanna_net::app_claim::sign(&app, &device, at - 60), at).unwrap(), 1);
        link.report();
        let asked = asked.lock().unwrap();
        assert_eq!(asked[1].0, "/v1/where", "a new claim is reported at once, not at the next minute");
        assert_eq!(asked[1].1["apps"], json!([claim]), "the newest claim of a key is the one kept");
    }

    #[test]
    fn a_machine_holds_few_app_keys_and_drops_those_that_lapsed() {
        let device = secret(1).public().to_string();
        let (link, _) = link(&device, json!({ "devices": [] }));
        let at = now();
        for n in 0..kanna_net::app_claim::MAX as u8 + 2 {
            link.take_app(&kanna_net::app_claim::sign(&secret(10 + n), &device, at - 100 + n as u64), at).unwrap();
        }
        let held = link.apps(at);
        assert_eq!(held.len(), kanna_net::app_claim::MAX);
        assert!(!held.iter().any(|claim| claim["key"] == secret(10).public().to_string().as_str()), "the oldest gives way");
        assert_eq!(link.apps(at + 30 * 86400 - 95).len(), 4, "a claim lapses 30 days after it was signed");
    }

    #[test]
    fn what_the_service_refuses_is_kept_for_kanna_cloud_to_show() {
        let device = secret(1).public().to_string();
        let refusal = json!([{ "key": secret(2).public().to_string(), "error": "app_elsewhere", "message": "the app's key is registered to a device on another Kanna Cloud account" }]);
        let (link, _) = link(&device, json!({ "devices": [], "apps_refused": refusal }));
        link.report();
        assert_eq!(json!(*link.refused.lock().unwrap()), refusal);
    }

    #[test]
    fn a_passkey_challenge_is_built_here_from_this_machines_key() {
        let device = secret(1).public().to_string();
        let (r, at) = ("ab".repeat(32), 1_797_000_000u64);
        let expected = kanna_net::cloud_proof::challenge(secret(1).public().as_bytes(), &kanna_net::unhex(&r).unwrap(), false, at);
        let begun = challenged(json!({ "rpId": "cloud.example", "r": r, "at": at, "phone": false, "challenge": "the-workers-own" }), &device).unwrap();
        assert_eq!(begun["challenge"], expected, "never the bytes the Worker sent");
        assert_eq!(challenged(json!({ "r": r, "at": at, "phone": true }), &device).unwrap_err().code, "bad_reply");
        assert_eq!(challenged(json!({ "r": "abcd", "at": at }), &device).unwrap_err().code, "bad_reply");
        assert_eq!(challenged(json!({ "r": r }), &device).unwrap_err().code, "bad_reply");
    }

    #[test]
    fn another_machine_cant_report_an_app_key_here() {
        let asked = json!({ "id": 4, "cmd": "cloud", "args": { "action": "app", "claim": {} } });
        assert_eq!(crate::machines::refuse_remote(&asked).unwrap()["error"]["code"], "local_only");
        assert!(crate::machines::refuse_remote(&json!({ "id": 5, "cmd": "cloud", "args": { "action": "status" } })).is_none());
    }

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
