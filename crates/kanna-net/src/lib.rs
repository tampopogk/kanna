pub mod app_claim;
mod bonjour;
mod client;
pub mod cloud;
pub mod cloud_proof;
mod homing;
pub mod link_state;
pub mod log;
mod meter;
mod node;
pub mod pair;
pub mod phone;
pub mod protocol;
pub mod worker;

pub use iroh::SecretKey;
pub use bonjour::SERVICE as BONJOUR_SERVICE;
pub use client::{Client, LineRecv, LineSend};
pub use homing::PATIENCE;
pub use meter::{Bytes, Traffic};
pub use node::{Config, Failure, Host, Node, DEFAULT_PORT};

use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

pub const ALPN: &[u8] = b"kanna/1";

pub fn relay_mode() -> iroh::RelayMode {
    iroh::RelayMode::Custom(iroh::RelayMap::empty())
}

#[derive(Clone, Debug, PartialEq)]
pub struct Relay {
    pub url: iroh::RelayUrl,
    pub token: Option<String>,
}

impl Relay {
    pub fn new(url: &str, token: Option<&str>) -> Result<Relay, Failure> {
        let token = token.map(str::trim).filter(|t| !t.is_empty()).map(String::from);
        Ok(Relay { url: relay_url(url)?, token })
    }

    pub fn from_request(request: &Value) -> Result<Option<Relay>, Failure> {
        request["relay"].as_str().map(|url| Relay::new(url, request["relay_token"].as_str())).transpose()
    }

    pub(crate) fn config(&self) -> std::sync::Arc<iroh::RelayConfig> {
        let config: iroh::RelayConfig = self.url.clone().into();
        std::sync::Arc::new(match &self.token {
            Some(token) => config.with_auth_token(token.clone()),
            None => config,
        })
    }
}

pub fn relay_url(text: &str) -> Result<iroh::RelayUrl, Failure> {
    let url: iroh::RelayUrl = text.parse().map_err(|_| Failure::new("bad_request", format!("\"{text}\" isn't a relay's URL: give one like https://relay.example.com")))?;
    match url.scheme() {
        "https" | "http" => Ok(url),
        _ => Err(Failure::new("bad_request", format!("\"{text}\" isn't a relay's URL: it starts with https://"))),
    }
}

pub const ACCOUNTS: &str = "accounts";

pub const KINDS: &[&str] = &["control", "file", "port", "sync", "job", "transfer"];

#[derive(Clone, Debug, PartialEq)]
pub struct Refused {
    pub code: &'static str,
}

impl Refused {
    pub fn new(code: &'static str) -> Refused {
        Refused { code }
    }

    pub fn message(&self) -> &'static str {
        match self.code {
            "bad_signature" => "a signature doesn't verify",
            "wrong_log" => "it belongs to another peer log",
            "untrusted_signer" => "its signer wasn't trusted when it signed",
            "revoked" => "that key is revoked",
            "identity_mismatch" => "that name belongs to another key",
            "unpaired" => "it isn't paired with this machine",
            "untrusted_endpoint" => "that endpoint isn't trusted",
            "pake_confirmation_failed" => "the code didn't match",
            "bad_pake_message" => "the pairing exchange was malformed",
            "handoff_tampered" => "the peer log handed over was altered",
            "gesture_required" => "it wasn't confirmed in Kanna.app",
            "code_used" => "that code was used already",
            "code_expired" => "that code expired",
            "rate_limited" => "too many wrong codes: start pairing again",
            "already_paired" => "this machine is paired already",
            _ => "refused",
        }
    }
}

pub fn canonical(value: &Value) -> Vec<u8> {
    fn sorted(value: &Value) -> Value {
        match value {
            Value::Object(map) => {
                let mut keys: Vec<&String> = map.keys().collect();
                keys.sort();
                let mut out = Map::new();
                for key in keys {
                    out.insert(key.clone(), sorted(&map[key]));
                }
                Value::Object(out)
            }
            Value::Array(items) => Value::Array(items.iter().map(sorted).collect()),
            other => other.clone(),
        }
    }
    serde_json::to_vec(&sorted(value)).unwrap_or_default()
}

pub fn digest(value: &Value) -> String {
    hex(&Sha256::digest(canonical(value)))
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) || !text.is_ascii() {
        return None;
    }
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok()).collect()
}

pub fn is_key(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

pub fn read_key(path: &std::path::Path) -> Result<SecretKey, String> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    if let Ok(text) = std::fs::read_to_string(path) {
        let bytes: [u8; 32] = unhex(text.trim()).and_then(|b| b.try_into().ok()).ok_or_else(|| format!("{} isn't a device key", path.display()))?;
        return Ok(SecretKey::from_bytes(&bytes));
    }
    let secret = SecretKey::generate();
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path).map_err(|e| format!("can't make {}: {e}", path.display()))?;
    file.write_all(format!("{}\n", hex(&secret.to_bytes())).as_bytes()).map_err(|e| format!("can't write {}: {e}", path.display()))?;
    Ok(secret)
}
