use crate::accounts::Secrets;
use kanna_mux::json::{json, string, Map, Value};
use kanna_mux::{CoreHandle, KmuxError, Responder};
use kanna_net::cloud::Pin;
use kanna_net::Failure;
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const COMMAND: &str = "cloud";
const SECRET: &str = "cloud-account";
pub const ASK_WAIT: Duration = Duration::from_secs(30);
pub const MAKE_WAIT: Duration = Duration::from_secs(8 * 60);

pub type Done = Box<dyn FnOnce(Result<Value, Failure>) + Send>;
pub type Ask = Box<dyn Fn(Pin, Value, Duration, Done)>;

#[derive(Clone, Debug, PartialEq)]
pub struct Signed {
    pub account: String,
    pub email: String,
    pub key: String,
}

impl Signed {
    fn parse(text: &str) -> Option<Signed> {
        let value: Value = serde_json::from_str(text).ok()?;
        let field = |name: &str| string(&value, name).filter(|s| !s.is_empty()).map(String::from);
        Some(Signed { account: field("account")?, email: field("email")?, key: field("key")? })
    }

    fn text(&self) -> String {
        json!({ "account": self.account, "email": self.email, "key": self.key }).to_string()
    }
}

type Known = Arc<Mutex<Option<Option<Signed>>>>;

pub type Pinned = Box<dyn Fn() -> Option<Pin>>;
pub type Busy = Box<dyn Fn() -> Vec<String>>;

pub struct Link {
    pin: Pinned,
    secrets: Arc<dyn Secrets>,
    known: Known,
    ask: Ask,
    pub busy: RefCell<Option<Busy>>,
}

pub fn pin(built: &str, dev: bool, own_config: &Path) -> Option<Pin> {
    if dev {
        let configured = std::fs::read_to_string(own_config).ok().and_then(|text| serde_json::from_str::<Value>(&text).ok()).and_then(|config| config["cloud"]["service"].as_str().and_then(Pin::parse));
        if configured.is_some() {
            return configured;
        }
    }
    Pin::parse(built)
}

pub fn failed(failure: Failure) -> String {
    format!("{} [{}]", failure.message, failure.code)
}

fn error(failure: Failure) -> KmuxError {
    KmuxError::new(&failure.code, failure.message)
}

fn object(value: Value) -> Map {
    match value {
        Value::Object(mut map) => {
            map.remove("ok");
            map
        }
        _ => Map::new(),
    }
}

fn remember(known: &Known, signed: Option<Signed>) {
    *known.lock().unwrap_or_else(|p| p.into_inner()) = Some(signed);
}

impl Link {
    pub fn new(pin: Pinned, secrets: Arc<dyn Secrets>, ask: Ask) -> Rc<Link> {
        let link = Rc::new(Link { pin, secrets, known: Arc::default(), ask, busy: RefCell::default() });
        let (secrets, known) = (link.secrets.clone(), link.known.clone());
        let _ = std::thread::Builder::new().name("kanna.cloud-account".into()).spawn(move || {
            if let Ok(found) = secrets.read(SECRET) {
                let mut slot = known.lock().unwrap_or_else(|p| p.into_inner());
                if slot.is_none() {
                    *slot = Some(found.as_deref().and_then(Signed::parse));
                }
            }
        });
        link
    }

    pub fn service(&self) -> Option<Pin> {
        (self.pin)()
    }

    pub fn signed(&self) -> Option<Signed> {
        let cached = self.known.lock().unwrap_or_else(|p| p.into_inner()).clone();
        if let Some(signed) = cached {
            return signed;
        }
        let read = self.secrets.read(SECRET).ok()?;
        let signed = read.as_deref().and_then(Signed::parse);
        remember(&self.known, signed.clone());
        signed
    }

    fn pinned(&self) -> Result<Pin, Failure> {
        self.service().ok_or_else(|| Failure::new("no_cloud", "this build of Kanna names no Kanna Cloud service"))
    }

    pub fn ask(&self, mut request: Value, wait: Duration, done: Done) {
        let pin = match self.pinned() {
            Ok(pin) => pin,
            Err(failure) => return done(Err(failure)),
        };
        let Some(signed) = self.signed() else { return done(Err(Failure::new("no_account", "this Mac hasn't joined Kanna Cloud: kanna cloud join EMAIL"))) };
        request["key"] = json!(signed.key);
        (self.ask)(pin, request, wait, done);
    }

    pub fn install(self: &Rc<Self>, core: &CoreHandle) {
        let link = self.clone();
        core.add_command(COMMAND, Rc::new(move |args, responder| link.local(args, responder)));
    }

    fn local(&self, args: Value, responder: Responder) {
        let pin = match self.pinned() {
            Ok(pin) => pin,
            Err(failure) => return responder.reply(Err(error(failure))),
        };
        let action = string(&args, "action").unwrap_or("status");
        let email = string(&args, "email").map(|e| e.trim().to_lowercase()).unwrap_or_default();
        match action {
            "join" => {
                if email.is_empty() {
                    return responder.reply(Err(KmuxError::new("bad_request", "cloud join needs an EMAIL")));
                }
                (self.ask)(pin, json!({ "action": "join", "email": email }), ASK_WAIT, Box::new(move |reply| responder.reply(reply.map(object).map_err(error))));
            }
            "confirm" => {
                let code = string(&args, "code").unwrap_or_default().trim().to_string();
                if email.is_empty() || code.is_empty() {
                    return responder.reply(Err(KmuxError::new("bad_request", "cloud confirm needs the EMAIL and the CODE that was sent to it")));
                }
                let key = kanna_net::hex(&random_key());
                let (secrets, known) = (self.secrets.clone(), self.known.clone());
                let request = json!({ "action": "confirm", "email": email, "code": code, "key": key });
                (self.ask)(pin, request, ASK_WAIT, Box::new(move |reply| {
                    let joined = reply.map_err(error).and_then(|joined| {
                        let signed = Signed { account: string(&joined, "account").unwrap_or_default().to_string(), email: email.clone(), key };
                        secrets.write(SECRET, &signed.text()).map_err(|why| KmuxError::new("failed", format!("joined, but {why}: kanna cloud join again")))?;
                        remember(&known, Some(signed.clone()));
                        Ok(Map::from_iter([("account".to_string(), json!(signed.account)), ("email".to_string(), json!(signed.email))]))
                    });
                    responder.reply(joined);
                }));
            }
            "status" => {
                let Some(signed) = self.signed() else { return responder.reply(Ok(Map::from_iter([("joined".to_string(), json!(false)), ("service".to_string(), json!(pin.to_string()))]))) };
                let request = json!({ "action": "account", "key": signed.key });
                (self.ask)(pin.clone(), request, ASK_WAIT, Box::new(move |reply| {
                    responder.reply(Ok(match reply {
                        Ok(account) => {
                            let mut shown = object(account);
                            shown.insert("joined".into(), json!(true));
                            shown.insert("service".into(), json!(pin.to_string()));
                            shown
                        }
                        Err(failure) => Map::from_iter([("joined".to_string(), json!(true)), ("email".to_string(), json!(signed.email)), ("account".to_string(), json!(signed.account)), ("service".to_string(), json!(pin.to_string())), ("unreachable".to_string(), json!(failure.message))]),
                    }));
                }));
            }
            "leave" => {
                let Some(signed) = self.signed() else { return responder.reply(Err(KmuxError::new("no_account", "this Mac hasn't joined Kanna Cloud"))) };
                let busy = self.busy.borrow().as_ref().map(|busy| busy()).unwrap_or_default();
                if !busy.is_empty() {
                    return responder.reply(Err(KmuxError::new("busy", format!("{} still on the cloud from this Mac: finish {} first", busy.join(", "), if busy.len() == 1 { "it" } else { "them" }))));
                }
                let (secrets, known) = (self.secrets.clone(), self.known.clone());
                (self.ask)(pin, json!({ "action": "leave", "key": signed.key }), ASK_WAIT, Box::new(move |reply| {
                    let left = match reply {
                        Ok(_) => Ok(()),
                        Err(failure) if failure.code == "signed_out" => Ok(()),
                        Err(failure) => Err(error(failure)),
                    };
                    responder.reply(left.and_then(|()| {
                        secrets.delete(SECRET).map_err(|why| KmuxError::new("failed", format!("left, but {why}")))?;
                        remember(&known, None);
                        Ok(Map::from_iter([("left".to_string(), json!(true))]))
                    }));
                }));
            }
            other => responder.reply(Err(KmuxError::new("bad_request", format!("unknown cloud action \"{other}\" (status, join, confirm or leave)")))),
        }
    }
}

fn random_key() -> [u8; 32] {
    let mut key = [0u8; 32];
    getrandom::getrandom(&mut key).expect("no random numbers");
    key
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_dev_build_takes_the_service_from_your_own_config() {
        let dir = std::env::temp_dir().join(format!("kanna-cloud-pin-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let config = dir.join("config.json");
        let (built, mine) = (kanna_net::SecretKey::generate().public().to_string(), kanna_net::SecretKey::generate().public().to_string());
        std::fs::write(&config, json!({ "cloud": { "service": format!("{mine}@127.0.0.1:7480") } }).to_string()).unwrap();
        let pinned = format!("{built}@cloud.example:7480");
        assert_eq!(pin(&pinned, true, &config).unwrap().key, mine);
        assert_eq!(pin(&pinned, false, &config).unwrap().key, built, "staging and production keep their pin");
        assert_eq!(pin("", false, &config), None);
        std::fs::write(&config, "{}").unwrap();
        assert_eq!(pin(&pinned, true, &config).unwrap().key, built);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_account_is_kept_whole_or_not_at_all() {
        let signed = Signed { account: "acct-1".into(), email: "a@b.co".into(), key: "ab".repeat(32) };
        assert_eq!(Signed::parse(&signed.text()), Some(signed));
        assert_eq!(Signed::parse(r#"{"account": "acct-1", "email": "a@b.co"}"#), None);
        assert_eq!(Signed::parse("not json"), None);
    }
}
