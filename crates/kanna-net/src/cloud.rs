use crate::{canonical, hex, is_key, log, Failure};
use data_encoding::BASE64URL_NOPAD;
use iroh::SecretKey;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::time::{SystemTime, UNIX_EPOCH};

pub const DOMAIN: &str = "kanna/cloud-devices/1";
pub const APPLE_ISSUER: &str = "https://appleid.apple.com";
pub const APPLE_KEYS: &str = "https://appleid.apple.com/auth/keys";
pub const TEST_ISSUER: &str = "https://kanna.test";
const MACHINE_AUDIENCES: &[&str] = &["dev.kanna.app", "dev.kanna.app.staging", "dev.kanna.app.dev", "build.kanna.cloud", "build.kanna.cloud.staging", "kanna.test"];
const PHONE_AUDIENCES: &[&str] = &["build.kanna.app", "build.kanna.app.staging", "build.kanna.app.dev", "kanna.test.phone"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Keys {
    pub apple: Vec<Value>,
    pub test: Option<Vec<Value>>,
}

impl Keys {
    fn of(&self, issuer: &str) -> Option<&[Value]> {
        match issuer {
            APPLE_ISSUER => Some(&self.apple),
            TEST_ISSUER => self.test.as_deref(),
            _ => None,
        }
    }

    pub fn missing(&self, proofs: &[&Value]) -> (bool, bool) {
        let mut wanted = (false, false);
        for proof in proofs {
            let Some((header, claims)) = parts(proof) else { continue };
            let kid = header["kid"].as_str().unwrap_or_default();
            let known = |keys: &[Value]| keys.iter().any(|k| k["kid"] == kid);
            match claims["iss"].as_str() {
                Some(APPLE_ISSUER) if !known(&self.apple) => wanted.0 = true,
                Some(TEST_ISSUER) if self.test.as_deref().is_some_and(|keys| !known(keys)) => wanted.1 = true,
                _ => {}
            }
        }
        wanted
    }

    pub fn learn_apple(&mut self, fetched: Vec<Value>) {
        for key in fetched {
            if !self.apple.iter().any(|k| k["kid"] == key["kid"]) {
                self.apple.push(key);
            }
        }
    }

    pub fn learn_test(&mut self, fetched: Vec<Value>) {
        self.test = Some(fetched);
    }

    pub fn to_json(&self) -> Value {
        json!({ "apple": self.apple, "test": self.test })
    }

    pub fn from_json(value: &Value) -> Keys {
        Keys { apple: value["apple"].as_array().cloned().unwrap_or_default(), test: value["test"].as_array().cloned() }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Checked {
    pub account: String,
    pub phone: bool,
    pub iat: u64,
}

fn decoded(part: &str) -> Option<Vec<u8>> {
    BASE64URL_NOPAD.decode(part.trim_end_matches('=').as_bytes()).ok()
}

fn parts(proof: &Value) -> Option<(Value, Value)> {
    let token = proof["token"].as_str()?;
    let mut pieces = token.split('.');
    let header = serde_json::from_slice(&decoded(pieces.next()?)?).ok()?;
    let claims = serde_json::from_slice(&decoded(pieces.next()?)?).ok()?;
    Some((header, claims))
}

pub fn nonce(key: &str, random: &str) -> String {
    hex(&Sha256::digest(format!("{key}.{random}").as_bytes()))
}

fn refused(code: &str, why: &str) -> Failure {
    Failure::new(code, why)
}

pub fn check(key: &str, proof: &Value, keys: &Keys) -> Result<Checked, Failure> {
    let bad = || refused("bad_proof", "its sign-in isn't a token Apple signed");
    let token = proof["token"].as_str().ok_or_else(|| refused("no_proof", "it brought no proof of its sign-in: sign in again on it"))?;
    let random = proof["random"].as_str().unwrap_or_default();
    let pieces: Vec<&str> = token.split('.').collect();
    let [head, body, signature] = pieces.as_slice() else { return Err(bad()) };
    let (header, claims) = parts(proof).ok_or_else(bad)?;
    if header["alg"] != "RS256" {
        return Err(bad());
    }
    let issuer = claims["iss"].as_str().unwrap_or_default();
    let published = keys.of(issuer).ok_or_else(|| refused("other_issuer", "its sign-in isn't Apple's"))?;
    let jwk = published.iter().find(|k| k["kid"] == header["kid"]).ok_or_else(|| refused("unknown_key", "can't be checked: Apple no longer publishes the key its sign-in was signed with; sign in again on it"))?;
    let n = jwk["n"].as_str().and_then(decoded).ok_or_else(bad)?;
    let e = jwk["e"].as_str().and_then(decoded).ok_or_else(bad)?;
    let signature = decoded(signature).ok_or_else(bad)?;
    ring::signature::RsaPublicKeyComponents { n, e }.verify(&ring::signature::RSA_PKCS1_2048_8192_SHA256, format!("{head}.{body}").as_bytes(), &signature).map_err(|_| bad())?;
    let audiences: Vec<&str> = match &claims["aud"] {
        Value::String(one) => vec![one.as_str()],
        Value::Array(many) => many.iter().filter_map(Value::as_str).collect(),
        _ => vec![],
    };
    let phone = audiences.iter().any(|a| PHONE_AUDIENCES.contains(a));
    if !phone && !audiences.iter().any(|a| MACHINE_AUDIENCES.contains(a)) {
        return Err(refused("other_app", "its sign-in was for another app than Kanna"));
    }
    let subject = claims["sub"].as_str().filter(|s| !s.is_empty()).ok_or_else(bad)?;
    if claims["nonce"].as_str() != Some(nonce(key, random).as_str()) {
        return Err(refused("other_key", "its sign-in was made for another device's key"));
    }
    let provider = if issuer == APPLE_ISSUER { "apple" } else { "test" };
    Ok(Checked { account: format!("{provider}:{subject}"), phone, iat: claims["iat"].as_u64().unwrap_or(0) })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Passkey {
    pub credential: String,
    pub public_key: String,
    pub added_by: Option<String>,
    pub link: Value,
    pub statement: Option<String>,
    pub way: Option<String>,
}

fn passkeys_of(reply: &Value) -> Vec<Passkey> {
    reply["passkeys"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| p["removed"].is_null())
        .filter_map(|p| {
            Some(Passkey {
                credential: p["credential"].as_str()?.to_string(),
                public_key: p["public_key"].as_str()?.to_string(),
                added_by: p["added_by"].as_str().filter(|k| is_key(k)).map(String::from),
                link: p["link"].clone(),
                statement: p["statement"].as_str().map(String::from),
                way: p["way"].as_str().map(String::from),
            })
        })
        .collect()
}

pub fn check_with(key: &str, proof: &Value, keys: &Keys, passkeys: &[Passkey], service: Option<&str>) -> Result<Checked, Failure> {
    if proof["provider"] != "passkey" {
        return check(key, proof, keys);
    }
    let credential = proof["credential"].as_str().unwrap_or_default();
    let passkey = passkeys.iter().find(|p| p.credential == credential).ok_or_else(|| refused("unknown_passkey", "its passkey isn't one of the account's"))?;
    let relying = service.and_then(crate::cloud_proof::Relying::of).ok_or_else(|| refused("no_cloud", "this device doesn't know which Kanna Cloud the passkey is for"))?;
    let (phone, at) = crate::cloud_proof::check_passkey(proof, key, &passkey.public_key, &relying).map_err(|code| match code {
        "wrong_challenge" => refused("other_key", "its passkey signed in another device's key"),
        _ => refused("bad_proof", "its passkey's signature doesn't check out"),
    })?;
    Ok(Checked { account: format!("passkey:{credential}"), phone, iat: at })
}

pub async fn refresh_keys(mut keys: Keys, reply: &Value, service: &str, test: bool) -> Result<Keys, Failure> {
    let proofs: Vec<&Value> = reply["devices"].as_array().into_iter().flatten().chain(reply.get("me").filter(|m| m.is_object())).map(|d| &d["proof"]).collect();
    if !test {
        keys.test = None;
    } else if keys.test.is_none() {
        keys.test = Some(vec![]);
    }
    let (apple, testing) = keys.missing(&proofs);
    if apple {
        keys.learn_apple(crate::worker::fetch_keys(APPLE_KEYS).await?);
    }
    if testing {
        keys.learn_test(crate::worker::fetch_keys(&format!("{service}/v1/test/keys")).await?);
    }
    Ok(keys)
}

pub async fn checked_account(service: &crate::worker::Service, keys: Keys, test: bool) -> Result<(Account, Keys, Value), Failure> {
    let mut reply = service.call("GET", "/v1/account", None).await?;
    reply["service"] = Value::String(service.url().to_string());
    let keys = refresh_keys(keys, &reply, service.url(), test).await?;
    let account = Account::from_reply(&service.key(), &reply, &keys, &BTreeSet::new())?;
    Ok((account, keys, reply))
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

pub fn removal(secret: &SecretKey, key: &str, until: u64) -> Value {
    let body = json!({ "domain": DOMAIN, "kind": "remove", "key": key, "until": until, "at": now(), "signer": secret.public().to_string() });
    let signature = log::sign(secret, &canonical(&body));
    json!({ "body": body, "signature": signature })
}

pub struct Removal {
    pub signer: String,
    pub key: String,
    pub until: u64,
}

pub fn removal_of(value: &Value) -> Option<Removal> {
    let body = &value["body"];
    if body["domain"] != DOMAIN || body["kind"] != "remove" {
        return None;
    }
    let signer = body["signer"].as_str()?;
    log::verify(signer, value["signature"].as_str()?, &canonical(body)).ok()?;
    let key = body["key"].as_str().filter(|k| is_key(k))?;
    Some(Removal { signer: signer.to_string(), key: key.to_string(), until: body["until"].as_u64()? })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub key: String,
    pub name: String,
    pub phone: bool,
    pub relay: Option<String>,
    pub addrs: Vec<String>,
    pub iat: u64,
    pub seen: Option<u64>,
    pub since: u64,
}

impl Device {
    fn to_json(&self) -> Value {
        json!({ "key": self.key, "name": self.name, "phone": self.phone, "relay": self.relay, "addrs": self.addrs, "iat": self.iat, "seen": self.seen, "since": self.since })
    }

    fn from_json(value: &Value) -> Option<Device> {
        Some(Device {
            key: value["key"].as_str().filter(|k| is_key(k))?.to_string(),
            name: value["name"].as_str().unwrap_or_default().to_string(),
            phone: value["phone"] == true,
            relay: value["relay"].as_str().map(String::from),
            addrs: value["addrs"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default(),
            iat: value["iat"].as_u64().unwrap_or(0),
            seen: value["seen"].as_u64(),
            since: value["since"].as_u64().unwrap_or(0),
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Account {
    pub id: String,
    pub me: String,
    pub iat: u64,
    pub devices: Vec<Device>,
    pub unchecked: BTreeMap<String, (String, String)>,
    pub removed: BTreeMap<String, u64>,
    pub removals: Vec<Value>,
    pub relay: Option<String>,
}

fn listed(value: &Value) -> Option<Device> {
    Some(Device {
        key: value["key"].as_str().filter(|k| is_key(k))?.to_string(),
        name: value["name"].as_str().unwrap_or_default().to_string(),
        phone: false,
        relay: value["relay"].as_str().filter(|r| r.starts_with("https://")).map(String::from),
        addrs: value["addrs"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).take(32).collect()).unwrap_or_default(),
        iat: 0,
        seen: value["last_seen"].as_u64(),
        since: value["since"].as_u64().unwrap_or(0),
    })
}

impl Account {
    pub fn from_reply(me: &str, reply: &Value, keys: &Keys, trusted: &BTreeSet<String>) -> Result<Account, Failure> {
        let mut rows: Vec<Value> = reply["devices"].as_array().cloned().unwrap_or_default();
        if reply["me"].is_object() {
            rows.push(reply["me"].clone());
        }
        let mine = rows.iter().find(|d| d["key"] == me).ok_or_else(|| Failure::new("signed_out", "this device isn't on the account"))?;
        let passkeys = passkeys_of(reply);
        let service = reply["service"].as_str();
        let checking = |key: &str, proof: &Value| check_with(key, proof, keys, &passkeys, service);
        let own = checking(me, &mine["proof"]).map_err(|f| Failure::new(&f.code, format!("this device's own sign-in can't be checked ({}): sign in again", f.message)))?;
        let mut account = Account { id: own.account.clone(), me: me.to_string(), iat: own.iat, relay: reply["relay"].as_str().filter(|r| r.starts_with("https://")).map(String::from), ..Default::default() };
        let mut proven: BTreeMap<String, Vec<Checked>> = BTreeMap::new();
        let mut failed: BTreeMap<String, String> = BTreeMap::new();
        for row in &rows {
            let Some(key) = row["key"].as_str().filter(|k| is_key(k)) else { continue };
            match checking(key, &row["proof"]) {
                Ok(checked) => proven.entry(key.to_string()).or_default().push(checked),
                Err(failure) => {
                    failed.insert(key.to_string(), failure.message);
                }
            }
        }
        let ties: Vec<(String, String)> = passkeys
            .iter()
            .filter_map(|passkey| {
                let (by, statement, way) = (passkey.added_by.as_deref()?, passkey.statement.as_deref()?, passkey.way.as_deref()?);
                let ours = format!("passkey:{}", passkey.credential);
                let linked = checking(by, &passkey.link).ok()?.account == ours;
                let vouched = log::verify(by, statement, crate::cloud_proof::way_statement(&passkey.credential, &passkey.public_key, way).as_bytes()).is_ok();
                let holds = proven.get(by).is_some_and(|checks| checks.iter().any(|c| c.account == way));
                (linked && vouched && holds).then(|| (way.to_string(), ours))
            })
            .collect();
        let mut ways: BTreeSet<String> = BTreeSet::from([own.account.clone()]);
        loop {
            let before = ways.len();
            for (a, b) in &ties {
                if ways.contains(a) || ways.contains(b) {
                    ways.insert(a.clone());
                    ways.insert(b.clone());
                }
            }
            if ways.len() == before {
                break;
            }
        }
        let proven: BTreeMap<String, Vec<Checked>> = proven.into_iter().map(|(key, checks)| (key, checks.into_iter().filter(|c| ways.contains(&c.account)).collect::<Vec<_>>())).filter(|(_, checks)| !checks.is_empty()).collect();
        let mut candidates = vec![];
        for row in rows.iter().filter(|d| d["key"] != me) {
            let Some(mut device) = listed(row) else { continue };
            match proven.get(&device.key) {
                Some(checks) => {
                    device.phone = checks.iter().any(|c| c.phone);
                    device.iat = checks.iter().map(|c| c.iat).max().unwrap_or(0);
                    candidates.push(device);
                }
                None => {
                    let why = failed.get(&device.key).cloned().unwrap_or_else(|| "its sign-in is another account's".into());
                    account.unchecked.insert(device.key.clone(), (device.name.clone(), why));
                }
            }
        }
        let anchors: BTreeSet<String> = trusted.iter().cloned().chain([me.to_string()]).collect();
        let iats: BTreeMap<String, u64> = candidates.iter().map(|d| (d.key.clone(), d.iat)).collect();
        let found: Vec<(Removal, &Value)> = reply["removals"].as_array().into_iter().flatten().filter_map(|v| Some((removal_of(v)?, v))).filter(|(r, _)| anchors.contains(&r.signer) || iats.contains_key(&r.signer)).collect();
        let barred = |r: &Removal| iats.get(&r.key).is_some_and(|iat| *iat <= r.until);
        let first: BTreeSet<(String, String)> = found.iter().filter(|(r, _)| barred(r)).map(|(r, _)| (r.signer.clone(), r.key.clone())).collect();
        let removed_first: BTreeSet<&String> = first.iter().map(|(_, key)| key).collect();
        let mutual = |signer: &String, key: &String| first.contains(&(key.clone(), signer.clone()));
        for (removal, value) in &found {
            let counts = anchors.contains(&removal.signer) || !removed_first.contains(&removal.signer) || mutual(&removal.signer, &removal.key);
            if !counts {
                continue;
            }
            account.removals.push((*value).clone());
            let until = account.removed.entry(removal.key.clone()).or_insert(0);
            *until = (*until).max(removal.until);
        }
        candidates.retain(|d| account.removed.get(&d.key).is_none_or(|until| d.iat > *until));
        candidates.sort_by(|a, b| (a.since, &a.key).cmp(&(b.since, &b.key)));
        account.devices = candidates;
        Ok(account)
    }

    pub fn device(&self, key: &str) -> Option<&Device> {
        self.devices.iter().find(|d| d.key == key)
    }

    pub fn remove(&mut self, removal: Value) {
        if let Some(found) = removal_of(&removal).filter(|r| r.signer == self.me) {
            let until = self.removed.entry(found.key.clone()).or_insert(0);
            *until = (*until).max(found.until);
            self.devices.retain(|d| d.key != found.key);
            self.removals.push(removal);
        }
    }

    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "me": self.me,
            "iat": self.iat,
            "devices": self.devices.iter().map(Device::to_json).collect::<Vec<_>>(),
            "unchecked": self.unchecked.iter().map(|(key, (name, why))| json!({ "key": key, "name": name, "why": why })).collect::<Vec<_>>(),
            "removed": self.removed,
            "removals": self.removals,
            "relay": self.relay,
        })
    }

    pub fn from_json(value: &Value) -> Option<Account> {
        Some(Account {
            id: value["id"].as_str()?.to_string(),
            me: value["me"].as_str()?.to_string(),
            iat: value["iat"].as_u64().unwrap_or(0),
            devices: value["devices"].as_array().into_iter().flatten().filter_map(Device::from_json).collect(),
            unchecked: value["unchecked"].as_array().into_iter().flatten().filter_map(|u| Some((u["key"].as_str()?.to_string(), (u["name"].as_str().unwrap_or_default().to_string(), u["why"].as_str().unwrap_or_default().to_string())))).collect(),
            removed: value["removed"].as_object().map(|m| m.iter().filter_map(|(k, v)| Some((k.clone(), v.as_u64()?))).collect()).unwrap_or_default(),
            removals: value["removals"].as_array().cloned().unwrap_or_default(),
            relay: value["relay"].as_str().map(String::from),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vector() -> (Value, String, Keys) {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../cloud/worker/test/vectors.json");
        let v: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let proof = json!({ "provider": "test", "token": v["proof"]["token"], "random": v["proof"]["random"] });
        let keys = Keys { apple: vec![], test: Some(vec![v["proof"]["jwk"].clone()]) };
        (proof, v["key"].as_str().unwrap().to_string(), keys)
    }

    #[test]
    fn a_good_proof_names_its_account() {
        let (proof, key, keys) = vector();
        assert_eq!(check(&key, &proof, &keys).unwrap(), Checked { account: "test:jerome".into(), phone: false, iat: 1765000000 });
    }

    #[test]
    fn another_key_another_random_or_a_forged_signature_fail() {
        let (proof, key, keys) = vector();
        assert_eq!(check(&"cd".repeat(32), &proof, &keys).unwrap_err().code, "other_key");
        let mut other = proof.clone();
        other["random"] = json!("ffff");
        assert_eq!(check(&key, &other, &keys).unwrap_err().code, "other_key");
        let token = proof["token"].as_str().unwrap();
        let mut pieces: Vec<String> = token.split('.').map(String::from).collect();
        let mut claims: Value = serde_json::from_slice(&decoded(&pieces[1]).unwrap()).unwrap();
        claims["sub"] = json!("mallory");
        pieces[1] = BASE64URL_NOPAD.encode(claims.to_string().as_bytes());
        let forged = json!({ "token": pieces.join("."), "random": proof["random"] });
        assert_eq!(check(&key, &forged, &keys).unwrap_err().code, "bad_proof");
    }

    #[test]
    fn an_unknown_key_or_issuer_cant_be_checked() {
        let (proof, key, keys) = vector();
        assert_eq!(check(&key, &proof, &Keys::default()).unwrap_err().code, "other_issuer");
        let none = Keys { apple: vec![], test: Some(vec![]) };
        assert_eq!(check(&key, &proof, &none).unwrap_err().code, "unknown_key");
        assert_eq!(keys.missing(&[&proof]), (false, false));
        assert_eq!(none.missing(&[&proof]), (false, true));
    }

    fn seeded() -> (SecretKey, Value) {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../cloud/worker/test/vectors.json");
        let v: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let seed: [u8; 32] = crate::unhex(v["seed"].as_str().unwrap()).unwrap().try_into().unwrap();
        (SecretKey::from_bytes(&seed), v["proof"].clone())
    }

    fn proof(v: &Value, token: &str) -> Value {
        json!({ "provider": "test", "token": token, "random": v["random"] })
    }

    fn reply(me: &SecretKey, v: &Value, vm_token: &str, removals: Vec<Value>) -> Value {
        json!({
            "me": { "key": me.public().to_string(), "name": "mbp", "proof": proof(v, v["token"].as_str().unwrap()) },
            "devices": [
                { "key": v["vm"]["key"], "name": "vm", "since": 2, "proof": proof(v, vm_token), "addrs": ["10.0.0.2:7470"] },
                { "key": v["other"]["key"], "name": "theirs", "since": 3, "proof": proof(v, v["other"]["token"].as_str().unwrap()) },
                { "key": v["phone"]["key"], "name": "iPhone", "since": 4, "proof": proof(v, v["phone"]["token"].as_str().unwrap()) },
                { "key": "12".repeat(32), "name": "forged", "since": 5, "proof": proof(v, v["token"].as_str().unwrap()) },
            ],
            "removals": removals,
        })
    }

    #[test]
    fn the_account_keeps_only_devices_whose_proof_checks_out_here() {
        let (me, v) = seeded();
        let keys = Keys { apple: vec![], test: Some(vec![v["jwk"].clone()]) };
        let account = Account::from_reply(&me.public().to_string(), &reply(&me, &v, v["vm"]["token"].as_str().unwrap(), vec![]), &keys, &BTreeSet::new()).unwrap();
        assert_eq!(account.id, "test:jerome");
        let kept: Vec<(&str, bool)> = account.devices.iter().map(|d| (d.name.as_str(), d.phone)).collect();
        assert_eq!(kept, [("vm", false), ("iPhone", true)]);
        assert_eq!(account.unchecked.get(v["other"]["key"].as_str().unwrap()).unwrap().1, "its sign-in is another account's");
        assert!(account.unchecked.get(&"12".repeat(32)).unwrap().1.contains("another device's key"));
        let lost = Account::from_reply(&me.public().to_string(), &reply(&me, &v, "", vec![]), &Keys::default(), &BTreeSet::new());
        assert_eq!(lost.unwrap_err().code, "other_issuer");
    }

    #[test]
    fn a_removal_bars_the_sign_in_it_was_made_against_and_only_a_trusted_signer_counts() {
        let (me, v) = seeded();
        let keys = Keys { apple: vec![], test: Some(vec![v["jwk"].clone()]) };
        let vm = v["vm"]["key"].as_str().unwrap();
        let iat = v["iat"].as_u64().unwrap();
        let names = |a: &Account| a.devices.iter().map(|d| d.name.clone()).collect::<Vec<_>>();
        let of = |token: &str, removals: Vec<Value>| Account::from_reply(&me.public().to_string(), &reply(&me, &v, token, removals), &keys, &BTreeSet::new()).unwrap();
        let first = v["vm"]["token"].as_str().unwrap();
        let later = v["vm"]["later"].as_str().unwrap();
        assert_eq!(names(&of(first, vec![removal(&me, vm, iat)])), ["iPhone"]);
        assert_eq!(names(&of(later, vec![removal(&me, vm, iat)])), ["vm", "iPhone"], "a fresh sign-in after the removal counts");
        assert_eq!(names(&of(first, vec![removal(&SecretKey::generate(), vm, iat)])), ["vm", "iPhone"], "a stranger's removal doesn't count");
        let mut tampered = removal(&me, vm, iat - 1);
        tampered["body"]["until"] = json!(iat);
        assert_eq!(names(&of(first, vec![tampered])), ["vm", "iPhone"]);
        let mut account = of(first, vec![]);
        account.remove(removal(&me, vm, iat));
        assert_eq!(names(&account), ["iPhone"]);
        assert_eq!(Account::from_json(&account.to_json()).unwrap(), account);
    }

    #[test]
    fn a_removed_device_cant_remove_others_but_two_that_remove_each_other_both_go() {
        let (seeded_secret, v) = seeded();
        let keys = Keys { apple: vec![], test: Some(vec![v["jwk"].clone()]) };
        let iat = v["iat"].as_u64().unwrap();
        let mbp = seeded_secret.public().to_string();
        let vm = v["vm"]["key"].as_str().unwrap();
        let phone = v["phone"]["key"].as_str().unwrap();
        let studio = SecretKey::generate();
        let trusted: BTreeSet<String> = [studio.public().to_string()].into();
        let as_phone = |removals: Vec<Value>| {
            let whole = json!({
                "me": { "key": phone, "proof": proof(&v, v["phone"]["token"].as_str().unwrap()) },
                "devices": [
                    { "key": mbp, "name": "mbp", "since": 1, "proof": proof(&v, v["token"].as_str().unwrap()) },
                    { "key": vm, "name": "vm", "since": 2, "proof": proof(&v, v["vm"]["token"].as_str().unwrap()) },
                ],
                "removals": removals,
            });
            let account = Account::from_reply(phone, &whole, &keys, &trusted).unwrap();
            account.devices.iter().map(|d| d.name.clone()).collect::<Vec<_>>()
        };
        assert_eq!(as_phone(vec![removal(&seeded_secret, vm, iat)]), ["mbp"], "a device on the account removes another");
        assert_eq!(as_phone(vec![removal(&studio, &mbp, iat), removal(&seeded_secret, vm, iat)]), ["vm"], "once removed, its removals don't count");
        assert_eq!(as_phone(vec![removal(&seeded_secret, &mbp, iat - 1)]), ["mbp", "vm"], "a removal made against an older sign-in");
    }


    struct Authenticator {
        pair: ring::signature::EcdsaKeyPair,
        credential: String,
        cose: String,
    }

    const SERVICE: &str = "http://localhost:8790";

    impl Authenticator {
        fn new(credential: &str) -> Authenticator {
            let rng = ring::rand::SystemRandom::new();
            let alg = &ring::signature::ECDSA_P256_SHA256_ASN1_SIGNING;
            let pkcs8 = ring::signature::EcdsaKeyPair::generate_pkcs8(alg, &rng).unwrap();
            let pair = ring::signature::EcdsaKeyPair::from_pkcs8(alg, pkcs8.as_ref(), &rng).unwrap();
            let point = ring::signature::KeyPair::public_key(&pair).as_ref().to_vec();
            let cose = [&[0xa5, 0x01, 0x02, 0x03, 0x26, 0x20, 0x01, 0x21, 0x58, 0x20][..], &point[1..33], &[0x22, 0x58, 0x20], &point[33..65]].concat();
            Authenticator { pair, credential: BASE64URL_NOPAD.encode(credential.as_bytes()), cose: BASE64URL_NOPAD.encode(&cose) }
        }

        fn sign_in(&self, key: &str, phone: bool, at: u64) -> Value {
            let r = [7u8; 32];
            let challenge = crate::cloud_proof::challenge(&crate::unhex(key).unwrap(), &r, phone, at);
            let client = json!({ "type": "webauthn.get", "challenge": challenge, "origin": SERVICE }).to_string();
            let data = [Sha256::digest(b"localhost").as_slice(), &[0x05, 0, 0, 0, 0]].concat();
            let signed = [data.as_slice(), &Sha256::digest(client.as_bytes())].concat();
            let signature = self.pair.sign(&ring::rand::SystemRandom::new(), &signed).unwrap();
            json!({
                "provider": "passkey", "r": hex(&r), "phone": phone, "at": at, "credential": self.credential,
                "clientDataJSON": BASE64URL_NOPAD.encode(client.as_bytes()), "authenticatorData": BASE64URL_NOPAD.encode(&data),
                "signature": BASE64URL_NOPAD.encode(signature.as_ref()),
            })
        }

        fn row(&self, added_by: Option<&str>, link: Value) -> Value {
            json!({ "credential": self.credential, "public_key": self.cose, "added_by": added_by, "link": link, "removed": null })
        }

        fn added(&self, by: &SecretKey, way: &str) -> Value {
            let key = by.public().to_string();
            let mut row = self.row(Some(&key), self.sign_in(&key, false, 5));
            row["way"] = way.into();
            row["statement"] = log::sign(by, crate::cloud_proof::way_statement(&self.credential, &self.cose, way).as_bytes()).into();
            row
        }
    }

    fn named(account: &Account) -> Vec<&str> {
        account.devices.iter().map(|d| d.name.as_str()).collect()
    }

    #[test]
    fn a_passkey_only_account_trusts_the_devices_its_passkey_signed_in() {
        let passkey = Authenticator::new("p1");
        let (me, box_, phone) = ("aa".repeat(32), "bb".repeat(32), "cc".repeat(32));
        let reply = json!({
            "service": SERVICE,
            "passkeys": [passkey.row(None, Value::Null)],
            "devices": [
                { "key": me, "name": "mbp", "since": 1, "proof": passkey.sign_in(&me, false, 10) },
                { "key": box_, "name": "box", "since": 2, "proof": passkey.sign_in(&box_, false, 20) },
                { "key": phone, "name": "iPhone", "since": 3, "proof": passkey.sign_in(&phone, true, 30) },
                { "key": "dd".repeat(32), "name": "forged", "since": 4, "proof": passkey.sign_in(&box_, false, 40) },
            ],
        });
        let account = Account::from_reply(&me, &reply, &Keys::default(), &BTreeSet::new()).unwrap();
        assert_eq!(account.id, format!("passkey:{}", passkey.credential));
        assert_eq!(named(&account), ["box", "iPhone"]);
        assert!(account.device(&phone).unwrap().phone);
        assert_eq!(account.device(&box_).unwrap().iat, 20);
        assert_eq!(account.unchecked["dd".repeat(32).as_str()].1, "its passkey signed in another device's key");
        let gone = json!({ "service": SERVICE, "passkeys": [], "devices": reply["devices"] });
        assert!(Account::from_reply(&me, &gone, &Keys::default(), &BTreeSet::new()).is_err());
    }

    #[test]
    fn a_passkey_tied_both_ways_to_an_apple_device_counts_both_ways() {
        let (mbp_secret, v) = seeded();
        let keys = Keys { apple: vec![], test: Some(vec![v["jwk"].clone()]) };
        let mbp = mbp_secret.public().to_string();
        let passkey = Authenticator::new("p1");
        let box_ = "bb".repeat(32);
        let devices = json!([
            { "key": mbp, "name": "mbp", "since": 1, "proof": proof(&v, v["token"].as_str().unwrap()) },
            { "key": v["vm"]["key"], "name": "vm", "since": 2, "proof": proof(&v, v["vm"]["token"].as_str().unwrap()) },
            { "key": box_, "name": "box", "since": 3, "proof": passkey.sign_in(&box_, false, 20) },
        ]);
        let reply = json!({ "service": SERVICE, "passkeys": [passkey.added(&mbp_secret, "test:jerome")], "devices": devices });
        let from_apple = Account::from_reply(&mbp, &reply, &keys, &BTreeSet::new()).unwrap();
        assert_eq!(named(&from_apple), ["vm", "box"]);
        let from_passkey = Account::from_reply(&box_, &reply, &keys, &BTreeSet::new()).unwrap();
        assert_eq!(named(&from_passkey), ["mbp", "vm"]);

        let mut unvouched = reply.clone();
        unvouched["passkeys"][0]["statement"] = Value::Null;
        assert!(named(&Account::from_reply(&box_, &unvouched, &keys, &BTreeSet::new()).unwrap()).is_empty());
        assert_eq!(named(&Account::from_reply(&mbp, &unvouched, &keys, &BTreeSet::new()).unwrap()), ["vm"]);
        let elsewhere = json!({ "service": SERVICE, "passkeys": [passkey.added(&mbp_secret, "test:someone")], "devices": devices });
        assert!(named(&Account::from_reply(&box_, &elsewhere, &keys, &BTreeSet::new()).unwrap()).is_empty());
        let mut unlinked = reply.clone();
        unlinked["passkeys"][0]["link"] = passkey.sign_in(&box_, false, 5);
        assert!(named(&Account::from_reply(&box_, &unlinked, &keys, &BTreeSet::new()).unwrap()).is_empty());
    }

    #[test]
    fn a_device_listed_again_with_a_strangers_proof_brings_in_no_new_way() {
        let (mbp_secret, v) = seeded();
        let keys = Keys { apple: vec![], test: Some(vec![v["jwk"].clone()]) };
        let mbp = mbp_secret.public().to_string();
        let stranger = Authenticator::new("theirs");
        let (vm, intruder) = (v["vm"]["key"].as_str().unwrap().to_string(), "ee".repeat(32));
        let reply = json!({
            "service": SERVICE,
            "passkeys": [stranger.row(None, Value::Null)],
            "devices": [
                { "key": mbp, "name": "mbp", "since": 1, "proof": proof(&v, v["token"].as_str().unwrap()) },
                { "key": vm, "name": "vm", "since": 2, "proof": proof(&v, v["vm"]["token"].as_str().unwrap()) },
                { "key": vm, "name": "vm", "since": 2, "proof": stranger.sign_in(&vm, false, 9) },
                { "key": mbp, "name": "mbp", "since": 1, "proof": stranger.sign_in(&mbp, false, 9) },
                { "key": intruder, "name": "intruder", "since": 3, "proof": stranger.sign_in(&intruder, false, 10) },
            ],
        });
        let account = Account::from_reply(&mbp, &reply, &keys, &BTreeSet::new()).unwrap();
        assert!(!account.devices.is_empty() && account.devices.iter().all(|d| d.key == vm));
        assert_eq!(account.id, "test:jerome");
        assert!(account.device(&intruder).is_none());
        assert!(account.unchecked.contains_key(&intruder));
    }

    #[test]
    fn a_link_another_device_claims_doesnt_tie_its_account_to_the_passkey() {
        let (theirs, v) = seeded();
        let keys = Keys { apple: vec![], test: Some(vec![v["jwk"].clone()]) };
        let theirs = theirs.public().to_string();
        let passkey = Authenticator::new("p1");
        let mine = "bb".repeat(32);
        let reply = json!({
            "service": SERVICE,
            "passkeys": [passkey.row(Some(&theirs), passkey.sign_in(&mine, false, 5))],
            "devices": [
                { "key": mine, "name": "box", "since": 1, "proof": passkey.sign_in(&mine, false, 20) },
                { "key": theirs, "name": "theirs", "since": 2, "proof": proof(&v, v["token"].as_str().unwrap()) },
                { "key": v["vm"]["key"], "name": "vm", "since": 3, "proof": proof(&v, v["vm"]["token"].as_str().unwrap()) },
            ],
        });
        let account = Account::from_reply(&mine, &reply, &keys, &BTreeSet::new()).unwrap();
        assert!(named(&account).is_empty());
        assert_eq!(account.unchecked.len(), 2);
        let elsewhere = json!({ "service": "https://cloud.example", "passkeys": reply["passkeys"], "devices": reply["devices"] });
        assert!(Account::from_reply(&mine, &elsewhere, &keys, &BTreeSet::new()).is_err());
    }
}