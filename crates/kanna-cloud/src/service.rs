use kanna_net::cloud::{ok, refused};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub const CODE_LIFETIME: u64 = 10 * 60;
pub const CODE_TRIES: u32 = 5;
pub const CODE_EVERY: u64 = 60;
pub const CODES_AN_HOUR: usize = 5;
pub const VOUCHER_LIFETIME: u64 = 7 * 24 * 60 * 60;
pub const RENEW_UNDER: u64 = 3 * 24 * 60 * 60;
const WITHDRAWN_KEPT: u64 = 30 * 24 * 60 * 60;

pub trait Backend: Send + Sync {
    fn make(&self, task: &str, devices: &[String]) -> Result<Value, String>;
    fn release(&self, instance: &str) -> Result<(), String>;
}

pub trait Mail: Send + Sync {
    fn send(&self, to: &str, subject: &str, body: &str) -> Result<(), String>;
}

struct Pending {
    code: String,
    expires: u64,
    tries: u32,
}

pub struct Service {
    dir: PathBuf,
    secret: kanna_net::SecretKey,
    backend: Box<dyn Backend>,
    mail: Box<dyn Mail>,
    now: Box<dyn Fn() -> u64 + Send + Sync>,
    pending: Mutex<HashMap<String, Pending>>,
    sent: Mutex<HashMap<String, Vec<u64>>>,
    making: Mutex<Vec<(String, String)>>,
    files: Mutex<()>,
    pub code_every: u64,
}

fn hash(key: &str) -> String {
    kanna_net::hex(&Sha256::digest(key.as_bytes()))
}

fn valid_email(email: &str) -> bool {
    let Some((user, domain)) = email.split_once('@') else { return false };
    email.len() <= 254 && !user.is_empty() && !domain.contains('@') && domain.contains('.') && !domain.starts_with('.') && !domain.ends_with('.') && !email.chars().any(|c| c.is_whitespace() || c.is_control() || "<>\"',;".contains(c))
}

fn valid_task(task: &str) -> bool {
    task.len() == 13 && task.starts_with("task-") && task[5..].bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

fn valid_account_key(key: &str) -> bool {
    key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_default()
}

pub fn write_whole(path: &Path, value: &Value) -> Result<(), String> {
    let part = path.with_extension("part");
    std::fs::write(&part, format!("{}\n", serde_json::to_string_pretty(value).unwrap_or_default())).map_err(|e| format!("can't write {}: {e}", part.display()))?;
    std::fs::rename(&part, path).map_err(|e| format!("can't write {}: {e}", path.display()))
}

fn read_all(dir: &Path) -> Vec<Value> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| serde_json::from_str(&std::fs::read_to_string(e.path()).ok()?).ok())
        .collect()
}

impl Service {
    pub fn new(dir: PathBuf, secret: kanna_net::SecretKey, backend: Box<dyn Backend>, mail: Box<dyn Mail>, now: Box<dyn Fn() -> u64 + Send + Sync>) -> Result<Service, String> {
        for sub in ["accounts", "vms"] {
            std::fs::create_dir_all(dir.join(sub)).map_err(|e| format!("can't make {}: {e}", dir.join(sub).display()))?;
        }
        Ok(Service { dir, secret, backend, mail, now, pending: Mutex::default(), sent: Mutex::default(), making: Mutex::default(), files: Mutex::new(()), code_every: CODE_EVERY })
    }

    pub fn key(&self) -> String {
        self.secret.public().to_string()
    }

    fn accounts(&self) -> PathBuf {
        self.dir.join("accounts")
    }

    fn vms(&self) -> PathBuf {
        self.dir.join("vms")
    }

    pub fn handle(&self, remote: &str, request: Value) -> Value {
        let action = text(&request, "action");
        let answer = match action {
            "join" => self.join(&request),
            "confirm" => self.confirm(remote, &request),
            "account" | "task" | "vouchers" | "release" | "leave" => match self.signed_in(remote, &request) {
                Ok(account) => match action {
                    "account" => self.account(remote, &account),
                    "task" => self.task(remote, &account, &request),
                    "vouchers" => self.vouchers(&account),
                    "release" => self.release(&account, &request),
                    _ => self.leave(remote, &account),
                },
                Err(refusal) => Err(refusal),
            },
            other => Err(refused("bad_request", format!("Kanna Cloud doesn't know \"{other}\""))),
        };
        answer.unwrap_or_else(|refusal| refusal)
    }

    fn join(&self, request: &Value) -> Result<Value, Value> {
        let email = text(request, "email").trim().to_lowercase();
        if !valid_email(&email) {
            return Err(refused("bad_request", format!("\"{email}\" isn't an email address")));
        }
        let now = (self.now)();
        {
            let mut sent = self.sent.lock().unwrap_or_else(|p| p.into_inner());
            let times = sent.entry(email.clone()).or_default();
            times.retain(|at| now < at + 3600);
            if times.last().is_some_and(|at| now < at + self.code_every) {
                return Err(refused("too_soon", "a code was sent to that address under a minute ago: use it, or wait a minute"));
            }
            if times.len() >= CODES_AN_HOUR {
                return Err(refused("too_soon", "five codes were sent to that address this hour: wait, then ask again"));
            }
            times.push(now);
        }
        let code = format!("{:06}", u32::from_le_bytes(random_bytes::<4>()) % 1_000_000);
        let body = format!("Your Kanna Cloud code is {code}\n\nType it where Kanna asks for it. It works for 10 minutes.\nIf you didn't ask to join Kanna Cloud, ignore this message.\n");
        self.mail.send(&email, &format!("Kanna Cloud code: {code}"), &body).map_err(|why| refused("failed", format!("couldn't send the code: {why}")))?;
        self.pending.lock().unwrap_or_else(|p| p.into_inner()).insert(email, Pending { code, expires: now + CODE_LIFETIME, tries: 0 });
        Ok(ok(json!({ "sent": true })))
    }

    fn confirm(&self, remote: &str, request: &Value) -> Result<Value, Value> {
        let email = text(request, "email").trim().to_lowercase();
        let key = text(request, "key");
        if !valid_account_key(key) {
            return Err(refused("bad_request", "an account key is 32 bytes in hex"));
        }
        let now = (self.now)();
        {
            let mut pending = self.pending.lock().unwrap_or_else(|p| p.into_inner());
            let Some(waiting) = pending.get_mut(&email) else { return Err(refused("expired", "no code is waiting for that address: kanna cloud join EMAIL sends one")) };
            if now >= waiting.expires || waiting.tries >= CODE_TRIES {
                pending.remove(&email);
                return Err(refused("expired", "that code has expired: kanna cloud join EMAIL sends another"));
            }
            if text(request, "code").trim() != waiting.code {
                waiting.tries += 1;
                return Err(refused("bad_code", "that isn't the code that was sent"));
            }
            pending.remove(&email);
        }
        let _files = self.files.lock().unwrap_or_else(|p| p.into_inner());
        let mut account = read_all(&self.accounts()).into_iter().find(|a| a["email"] == email.as_str()).unwrap_or_else(|| {
            json!({ "id": format!("acct-{}", kanna_net::hex(&random_bytes::<8>())), "email": email, "made": now, "devices": {}, "withdrawn": [] })
        });
        account["devices"][remote] = json!({ "hash": hash(key), "since": now });
        self.save_account(&account)?;
        Ok(ok(json!({ "account": account["id"], "email": email })))
    }

    fn save_account(&self, account: &Value) -> Result<(), Value> {
        write_whole(&self.accounts().join(format!("{}.json", text(account, "id"))), account).map_err(|why| refused("failed", why))
    }

    fn signed_in(&self, remote: &str, request: &Value) -> Result<Value, Value> {
        let key = text(request, "key");
        let wanted = hash(key);
        let signed_out = || refused("signed_out", "this Mac isn't signed in to Kanna Cloud: kanna cloud join EMAIL");
        if !valid_account_key(key) {
            return Err(signed_out());
        }
        read_all(&self.accounts()).into_iter().find(|a| a["devices"][remote]["hash"] == wanted.as_str()).ok_or_else(signed_out)
    }

    fn records_of(&self, account: &Value) -> Vec<Value> {
        let mut found: Vec<Value> = read_all(&self.vms()).into_iter().filter(|r| r["account"] == account["id"]).collect();
        found.sort_by_key(|r| r["created"].as_u64().unwrap_or(0));
        found
    }

    fn account(&self, remote: &str, account: &Value) -> Result<Value, Value> {
        let devices: Vec<Value> = account["devices"].as_object().into_iter().flatten().map(|(key, d)| json!({ "key": key, "since": d["since"], "me": key == remote })).collect();
        let tasks: Vec<Value> = self.records_of(account).iter().map(|r| r["task"].clone()).collect();
        let making: Vec<Value> = self.making.lock().unwrap_or_else(|p| p.into_inner()).iter().filter(|(a, _)| a == text(account, "id")).map(|(_, t)| json!(t)).collect();
        Ok(ok(json!({ "account": account["id"], "email": account["email"], "devices": devices, "tasks": tasks, "starting": making })))
    }

    fn vouched(record: &Value) -> Value {
        json!({ "task": record["task"], "vm": record["key"], "addrs": record["addrs"], "voucher": record["voucher"] })
    }

    fn task(&self, remote: &str, account: &Value, request: &Value) -> Result<Value, Value> {
        let task = text(request, "task");
        if !valid_task(task) {
            return Err(refused("bad_request", "a task's ID is task- and eight hex digits"));
        }
        let id = text(account, "id").to_string();
        if let Some(record) = self.records_of(account).into_iter().find(|r| r["task"] == task) {
            return Ok(ok(Service::vouched(&record)));
        }
        {
            let mut making = self.making.lock().unwrap_or_else(|p| p.into_inner());
            if making.iter().any(|(a, t)| *a == id && t == task) {
                return Err(refused("busy", format!("{task}'s VM is being made already")));
            }
            making.push((id.clone(), task.to_string()));
        }
        let mut devices = vec![remote.to_string()];
        devices.extend(account["devices"].as_object().into_iter().flatten().map(|(key, _)| key.clone()).filter(|key| key != remote));
        let made = self.backend.make(task, &devices);
        self.making.lock().unwrap_or_else(|p| p.into_inner()).retain(|(a, t)| !(*a == id && t == task));
        let mut record = made.map_err(|why| refused("failed", format!("no VM for {task}: {why}")))?;
        let vm = text(&record, "key").to_string();
        if !kanna_net::is_key(&vm) || text(&record, "instance").is_empty() {
            return Err(refused("failed", format!("no VM for {task}: the backend gave no instance and key")));
        }
        let now = (self.now)();
        record["account"] = json!(id);
        record["task"] = json!(task);
        record["devices"] = json!(devices);
        record["created"] = record.get("created").cloned().unwrap_or(json!(now));
        record["voucher"] = kanna_net::voucher::issue(&self.secret, &vm, &id, task, &devices, now + VOUCHER_LIFETIME);
        let _files = self.files.lock().unwrap_or_else(|p| p.into_inner());
        write_whole(&self.vms().join(format!("{}.json", text(&record, "instance"))), &record).map_err(|why| refused("failed", why))?;
        Ok(ok(Service::vouched(&record)))
    }

    fn vouchers(&self, account: &Value) -> Result<Value, Value> {
        let now = (self.now)();
        let _files = self.files.lock().unwrap_or_else(|p| p.into_inner());
        let mut vouchers = vec![];
        for mut record in self.records_of(account) {
            let expires = record["voucher"]["body"]["expires"].as_u64().unwrap_or(0);
            let devices: Vec<String> = record["devices"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect();
            if expires < now + RENEW_UNDER || record["voucher"]["body"]["devices"].is_null() {
                record["voucher"] = kanna_net::voucher::issue(&self.secret, text(&record, "key"), text(account, "id"), text(&record, "task"), &devices, now + VOUCHER_LIFETIME);
                write_whole(&self.vms().join(format!("{}.json", text(&record, "instance"))), &record).map_err(|why| refused("failed", why))?;
            }
            vouchers.push(Service::vouched(&record));
        }
        let withdrawn: Vec<Value> = account["withdrawn"].as_array().into_iter().flatten().map(|w| w["vm"].clone()).collect();
        Ok(ok(json!({ "vouchers": vouchers, "withdrawn": withdrawn })))
    }

    fn release(&self, account: &Value, request: &Value) -> Result<Value, Value> {
        let task = text(request, "task");
        let Some(record) = self.records_of(account).into_iter().find(|r| r["task"] == task) else {
            let gone = account["withdrawn"].as_array().into_iter().flatten().any(|w| w["task"] == task);
            return match gone {
                true => Ok(ok(json!({ "released": true }))),
                false => Err(refused("not_found", format!("{task} has no VM on this account"))),
            };
        };
        let instance = text(&record, "instance").to_string();
        self.backend.release(&instance).map_err(|why| refused("failed", format!("{task}'s VM isn't released yet: {why}")))?;
        let now = (self.now)();
        let _files = self.files.lock().unwrap_or_else(|p| p.into_inner());
        let _ = std::fs::remove_file(self.vms().join(format!("{instance}.json")));
        let mut fresh = read_all(&self.accounts()).into_iter().find(|a| a["id"] == account["id"]).unwrap_or_else(|| account.clone());
        let mut withdrawn: Vec<Value> = fresh["withdrawn"].as_array().cloned().unwrap_or_default();
        withdrawn.retain(|w| w["at"].as_u64().is_some_and(|at| now < at + WITHDRAWN_KEPT));
        withdrawn.push(json!({ "vm": record["key"], "task": task, "at": now }));
        fresh["withdrawn"] = json!(withdrawn);
        self.save_account(&fresh)?;
        Ok(ok(json!({ "released": true })))
    }

    fn leave(&self, remote: &str, account: &Value) -> Result<Value, Value> {
        let reaching: Vec<String> = self.records_of(account).iter().filter(|r| r["devices"].as_array().is_some_and(|d| d.iter().any(|k| k == remote))).map(|r| text(r, "task").to_string()).collect();
        if !reaching.is_empty() {
            return Err(refused("busy", format!("this Mac still reaches {} on the cloud: they finish first", reaching.join(", "))));
        }
        let _files = self.files.lock().unwrap_or_else(|p| p.into_inner());
        let mut fresh = read_all(&self.accounts()).into_iter().find(|a| a["id"] == account["id"]).unwrap_or_else(|| account.clone());
        if let Some(devices) = fresh["devices"].as_object_mut() {
            devices.remove(remote);
        }
        self.save_account(&fresh)?;
        Ok(ok(json!({ "left": true })))
    }
}

pub fn random_bytes<const N: usize>() -> [u8; N] {
    use std::io::Read;
    let mut buffer = [0u8; N];
    std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut buffer)).expect("no /dev/urandom");
    buffer
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::Arc;

    #[derive(Default)]
    struct Outbox(Mutex<Vec<(String, String)>>);

    impl Mail for Arc<Outbox> {
        fn send(&self, to: &str, _subject: &str, body: &str) -> Result<(), String> {
            self.0.lock().unwrap().push((to.to_string(), body.to_string()));
            Ok(())
        }
    }

    impl Outbox {
        fn code(&self) -> String {
            let body = self.0.lock().unwrap().last().unwrap().1.clone();
            body.split_whitespace().find(|w| w.len() == 6 && w.bytes().all(|b| b.is_ascii_digit())).unwrap().to_string()
        }
    }

    #[derive(Default)]
    struct Fake {
        made: Mutex<Vec<(String, Vec<String>)>>,
        released: Mutex<Vec<String>>,
    }

    impl Backend for Arc<Fake> {
        fn make(&self, task: &str, devices: &[String]) -> Result<Value, String> {
            self.made.lock().unwrap().push((task.to_string(), devices.to_vec()));
            let n = self.made.lock().unwrap().len();
            Ok(json!({ "instance": format!("kc-0000000{n}"), "host": "local", "key": kanna_net::SecretKey::generate().public().to_string(), "addrs": ["10.0.0.1:20001"] }))
        }

        fn release(&self, instance: &str) -> Result<(), String> {
            self.released.lock().unwrap().push(instance.to_string());
            Ok(())
        }
    }

    struct Rig {
        service: Service,
        outbox: Arc<Outbox>,
        fake: Arc<Fake>,
        clock: Arc<AtomicU64>,
        dir: PathBuf,
    }

    impl Drop for Rig {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn rig(name: &str) -> Rig {
        let dir = std::env::temp_dir().join(format!("kanna-cloud-service-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (outbox, fake, clock) = (Arc::new(Outbox::default()), Arc::new(Fake::default()), Arc::new(AtomicU64::new(1_000_000)));
        let ticking = clock.clone();
        let service = Service::new(dir.clone(), kanna_net::SecretKey::generate(), Box::new(fake.clone()), Box::new(outbox.clone()), Box::new(move || ticking.load(Ordering::SeqCst))).unwrap();
        Rig { service, outbox, fake, clock, dir }
    }

    fn device() -> String {
        kanna_net::SecretKey::generate().public().to_string()
    }

    fn account_key() -> String {
        kanna_net::hex(&random_bytes::<32>())
    }

    impl Rig {
        fn ask(&self, remote: &str, request: Value) -> Value {
            self.service.handle(remote, request)
        }

        fn join(&self, remote: &str, email: &str) -> String {
            assert_eq!(self.ask(remote, json!({ "action": "join", "email": email }))["ok"], true);
            let key = account_key();
            let joined = self.ask(remote, json!({ "action": "confirm", "email": email, "code": self.outbox.code(), "key": key }));
            assert_eq!(joined["ok"], true, "{joined}");
            self.clock.fetch_add(CODE_EVERY, Ordering::SeqCst);
            key
        }
    }

    fn code_of(reply: &Value) -> &str {
        reply["error"]["code"].as_str().unwrap_or("ok")
    }

    #[test]
    fn joining_takes_the_emailed_code_and_binds_the_key_to_the_mac() {
        let rig = rig("join");
        let mac = device();
        assert_eq!(code_of(&rig.ask(&mac, json!({ "action": "join", "email": "not an address" }))), "bad_request");
        assert_eq!(rig.ask(&mac, json!({ "action": "join", "email": "Ann@Example.com" }))["ok"], true);
        assert_eq!(rig.outbox.0.lock().unwrap()[0].0, "ann@example.com");
        assert_eq!(code_of(&rig.ask(&mac, json!({ "action": "join", "email": "ann@example.com" }))), "too_soon", "one code a minute");
        let key = account_key();
        let wrong = if rig.outbox.code() == "000000" { "111111" } else { "000000" };
        assert_eq!(code_of(&rig.ask(&mac, json!({ "action": "confirm", "email": "ann@example.com", "code": wrong, "key": key }))), "bad_code");
        let joined = rig.ask(&mac, json!({ "action": "confirm", "email": "ann@example.com", "code": rig.outbox.code(), "key": key }));
        assert_eq!(joined["email"], "ann@example.com");
        assert_eq!(code_of(&rig.ask(&mac, json!({ "action": "confirm", "email": "ann@example.com", "code": rig.outbox.code(), "key": key }))), "expired", "a code works once");
        let shown = rig.ask(&mac, json!({ "action": "account", "key": key }));
        assert_eq!((shown["account"].clone(), shown["devices"][0]["key"].clone()), (joined["account"].clone(), json!(mac)));
        assert_eq!(code_of(&rig.ask(&device(), json!({ "action": "account", "key": key }))), "signed_out", "the key works only from its own Mac");
        assert_eq!(code_of(&rig.ask(&mac, json!({ "action": "account", "key": account_key() }))), "signed_out");
        let stored = std::fs::read_to_string(rig.dir.join("accounts").join(format!("{}.json", joined["account"].as_str().unwrap()))).unwrap();
        assert!(!stored.contains(&key), "only the key's hash is kept");
    }

    #[test]
    fn a_code_expires_and_wrong_guesses_run_out() {
        let rig = rig("expire");
        let mac = device();
        rig.ask(&mac, json!({ "action": "join", "email": "a@b.co" }));
        rig.clock.fetch_add(CODE_LIFETIME, Ordering::SeqCst);
        assert_eq!(code_of(&rig.ask(&mac, json!({ "action": "confirm", "email": "a@b.co", "code": rig.outbox.code(), "key": account_key() }))), "expired");
        rig.ask(&mac, json!({ "action": "join", "email": "a@b.co" }));
        let right = rig.outbox.code();
        let wrong = if right == "000000" { "111111" } else { "000000" };
        for _ in 0..CODE_TRIES {
            assert_eq!(code_of(&rig.ask(&mac, json!({ "action": "confirm", "email": "a@b.co", "code": wrong, "key": account_key() }))), "bad_code");
        }
        assert_eq!(code_of(&rig.ask(&mac, json!({ "action": "confirm", "email": "a@b.co", "code": right, "key": account_key() }))), "expired");
        for _ in 0..CODES_AN_HOUR - 2 {
            rig.clock.fetch_add(CODE_EVERY, Ordering::SeqCst);
            assert_eq!(rig.ask(&mac, json!({ "action": "join", "email": "a@b.co" }))["ok"], true);
        }
        rig.clock.fetch_add(CODE_EVERY, Ordering::SeqCst);
        assert_eq!(code_of(&rig.ask(&mac, json!({ "action": "join", "email": "a@b.co" }))), "too_soon", "five an hour");
    }

    #[test]
    fn a_task_gets_a_vm_vouched_for_the_account_with_the_asking_mac_first() {
        let rig = rig("task");
        let (mbp, studio) = (device(), device());
        let key = rig.join(&mbp, "ann@example.com");
        let other = rig.join(&studio, "ann@example.com");
        assert_eq!(code_of(&rig.ask(&studio, json!({ "action": "task", "key": other, "task": "../etc" }))), "bad_request");
        let made = rig.ask(&studio, json!({ "action": "task", "key": other, "task": "task-0000beef" }));
        assert_eq!(made["ok"], true, "{made}");
        assert_eq!(rig.fake.made.lock().unwrap()[0].1, vec![studio.clone(), mbp.clone()], "the asking Mac is the VM's home");
        let checked = kanna_net::voucher::check(&made["voucher"], &rig.service.key(), 0).unwrap();
        let account = rig.ask(&mbp, json!({ "action": "account", "key": key }));
        assert_eq!((checked.vm.as_str(), checked.task.as_str(), checked.account.as_str()), (made["vm"].as_str().unwrap(), "task-0000beef", account["account"].as_str().unwrap()));
        assert_eq!(checked.devices, vec![studio.clone(), mbp.clone()], "the voucher names the devices the VM serves, so one Mac can check what another signed");
        assert_eq!(rig.ask(&studio, json!({ "action": "task", "key": other, "task": "task-0000beef" }))["vm"], made["vm"], "asking again makes no second VM");
        assert_eq!(rig.fake.made.lock().unwrap().len(), 1);
        let seen = rig.ask(&mbp, json!({ "action": "vouchers", "key": key }));
        assert_eq!(seen["vouchers"][0]["voucher"], made["voucher"], "the account's other Mac gets it too");
        let stranger = device();
        let theirs = rig.join(&stranger, "bob@example.com");
        assert_eq!(rig.ask(&stranger, json!({ "action": "vouchers", "key": theirs }))["vouchers"], json!([]), "another account sees none of it");
        assert_eq!(code_of(&rig.ask(&stranger, json!({ "action": "release", "key": theirs, "task": "task-0000beef" }))), "not_found");
    }

    #[test]
    fn vouchers_are_renewed_before_they_lapse_and_withdrawn_once_released() {
        let rig = rig("renew");
        let mbp = device();
        let key = rig.join(&mbp, "ann@example.com");
        let made = rig.ask(&mbp, json!({ "action": "task", "key": key, "task": "task-0000beef" }));
        let first = made["voucher"]["body"]["expires"].as_u64().unwrap();
        rig.clock.fetch_add(VOUCHER_LIFETIME - RENEW_UNDER - 10, Ordering::SeqCst);
        assert_eq!(rig.ask(&mbp, json!({ "action": "vouchers", "key": key }))["vouchers"][0]["voucher"]["body"]["expires"], first, "not yet");
        rig.clock.fetch_add(20, Ordering::SeqCst);
        let renewed = rig.ask(&mbp, json!({ "action": "vouchers", "key": key }))["vouchers"][0]["voucher"].clone();
        assert!(kanna_net::voucher::check(&renewed, &rig.service.key(), 0).unwrap().expires > first);
        assert_eq!(rig.ask(&mbp, json!({ "action": "release", "key": key, "task": "task-0000beef" }))["released"], true);
        assert_eq!(rig.fake.released.lock().unwrap().as_slice(), ["kc-00000001"]);
        let after = rig.ask(&mbp, json!({ "action": "vouchers", "key": key }));
        assert_eq!((after["vouchers"].clone(), after["withdrawn"].clone()), (json!([]), json!([made["vm"]])));
        assert_eq!(rig.ask(&mbp, json!({ "action": "release", "key": key, "task": "task-0000beef" }))["released"], true, "releasing twice is fine");
        assert_eq!(rig.fake.released.lock().unwrap().len(), 1);
    }

    #[test]
    fn a_mac_that_leaves_is_signed_out_and_the_others_stay() {
        let rig = rig("leave");
        let (mbp, studio) = (device(), device());
        let key = rig.join(&mbp, "ann@example.com");
        let other = rig.join(&studio, "ann@example.com");
        rig.ask(&studio, json!({ "action": "task", "key": other, "task": "task-0000beef" }));
        assert_eq!(code_of(&rig.ask(&mbp, json!({ "action": "leave", "key": key }))), "busy", "a VM still takes this Mac's streams");
        rig.ask(&studio, json!({ "action": "release", "key": other, "task": "task-0000beef" }));
        assert_eq!(rig.ask(&mbp, json!({ "action": "leave", "key": key }))["left"], true);
        assert_eq!(code_of(&rig.ask(&mbp, json!({ "action": "account", "key": key }))), "signed_out");
        assert_eq!(rig.ask(&studio, json!({ "action": "account", "key": other }))["devices"].as_array().unwrap().len(), 1);
    }
}
