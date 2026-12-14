use crate::{hex, Failure};
use iroh::SecretKey;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::sync::Once;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const DOMAIN: &str = "kanna/cloud/1";
const WAIT: Duration = Duration::from_secs(30);
const MAX_REPLY: usize = 1 << 20;

pub fn message(method: &str, path: &str, time: &str, nonce: &str, body: &[u8]) -> String {
    [DOMAIN, method, path, time, nonce, &hex(&Sha256::digest(body))].join("\n")
}

pub fn headers(secret: &SecretKey, method: &str, path: &str, time: &str, nonce: &str, body: &[u8]) -> [(&'static str, String); 4] {
    let signature = secret.sign(message(method, path, time, nonce, body).as_bytes());
    [("Kanna-Key", secret.public().to_string()), ("Kanna-Time", time.to_string()), ("Kanna-Nonce", nonce.to_string()), ("Kanna-Signature", hex(&signature.to_bytes()))]
}

pub fn base(text: &str) -> Option<String> {
    let text = text.trim().trim_end_matches('/');
    let (scheme, rest) = text.split_once("://")?;
    let host = rest.split(['/', '?', '#']).next()?;
    let name = host.rsplit_once(':').map_or(host, |(name, port)| if port.parse::<u16>().is_ok() { name } else { host });
    let fine = rest == host && !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b".-[]:".contains(&b));
    let loopback = matches!(name, "127.0.0.1" | "localhost" | "[::1]");
    (fine && (scheme == "https" || (scheme == "http" && loopback))).then(|| text.to_string())
}

pub async fn fetch_keys(url: &str) -> Result<Vec<Value>, Failure> {
    tls();
    let client = reqwest::Client::builder().timeout(WAIT).user_agent(concat!("kanna/", env!("CARGO_PKG_VERSION"))).build().map_err(unreachable)?;
    let reply = client.get(url).send().await.map_err(unreachable)?;
    if !reply.status().is_success() {
        return Err(Failure::new("unreachable", format!("{url} answered {}", reply.status())));
    }
    let bytes = reply.bytes().await.map_err(unreachable)?;
    if bytes.len() > MAX_REPLY {
        return Err(Failure::new("unreachable", format!("{url} answered too much")));
    }
    let value: Value = serde_json::from_slice(&bytes).map_err(|e| Failure::new("unreachable", format!("{url} didn't answer JSON: {e}")))?;
    Ok(value["keys"].as_array().cloned().unwrap_or_default())
}

#[derive(Clone)]
pub struct Service {
    base: String,
    secret: SecretKey,
    client: reqwest::Client,
}

fn tls() {
    static INSTALL: Once = Once::new();
    INSTALL.call_once(|| {
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}

fn unreachable(why: impl std::fmt::Display) -> Failure {
    Failure::new("unreachable", format!("Kanna Cloud can't be reached: {why}"))
}

impl Service {
    pub fn new(base_url: &str, secret: SecretKey) -> Result<Service, Failure> {
        let base = base(base_url).ok_or_else(|| Failure::new("no_cloud", format!("\"{base_url}\" isn't a Kanna Cloud URL")))?;
        tls();
        let client = reqwest::Client::builder().timeout(WAIT).user_agent(concat!("kanna/", env!("CARGO_PKG_VERSION"))).build().map_err(unreachable)?;
        Ok(Service { base, secret, client })
    }

    pub fn url(&self) -> &str {
        &self.base
    }

    pub fn key(&self) -> String {
        self.secret.public().to_string()
    }

    pub fn vouch(&self, sign: &Value, body: &mut Value) -> Result<(), Failure> {
        use crate::cloud_proof;
        let statement = if let Some(credential) = sign["removed"].as_str() {
            let account = sign["account"].as_str().ok_or_else(|| Failure::new("bad_request", "a removal names its account"))?;
            cloud_proof::way_removed_statement(account, credential)
        } else {
            let way = sign["way"].as_str().ok_or_else(|| Failure::new("bad_request", "vouching for a passkey names this device's own way in"))?;
            let phone = sign["phone"].as_bool().unwrap_or(false);
            let at = sign["at"].as_u64().ok_or_else(|| Failure::new("bad_request", "the passkey's challenge is missing"))?;
            let relying = cloud_proof::Relying::of(&self.base).ok_or_else(|| Failure::new("no_cloud", "no Kanna Cloud service"))?;
            let r = body["r"].as_str().and_then(crate::unhex).ok_or_else(|| Failure::new("bad_request", "the passkey's challenge is missing"))?;
            let made = cloud_proof::read_registration(
                body["clientDataJSON"].as_str().unwrap_or_default(),
                body["attestationObject"].as_str().unwrap_or_default(),
                self.secret.public().as_bytes(),
                &r,
                phone,
                at,
                &relying,
            )
            .map_err(|code| Failure::new(code, "that passkey wasn't made for this device, so it won't vouch for it"))?;
            body["way"] = Value::String(way.to_string());
            cloud_proof::way_statement(&made.credential, &made.public_key, way)
        };
        body["signature"] = Value::String(hex(&self.secret.sign(statement.as_bytes()).to_bytes()));
        Ok(())
    }

    pub async fn call(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Value, Failure> {
        let body = body.map(|b| b.to_string().into_bytes()).unwrap_or_default();
        let time = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs().to_string();
        let mut nonce = [0u8; 16];
        getrandom::getrandom(&mut nonce).map_err(|e| Failure::new("failed", format!("no random numbers: {e}")))?;
        let verb = reqwest::Method::from_bytes(method.as_bytes()).map_err(|_| Failure::new("bad_request", format!("no method {method}")))?;
        let mut request = self.client.request(verb, format!("{}{path}", self.base));
        for (name, value) in headers(&self.secret, method, path, &time, &hex(&nonce), &body) {
            request = request.header(name, value);
        }
        if !body.is_empty() {
            request = request.header("Content-Type", "application/json").body(body);
        }
        let reply = request.send().await.map_err(unreachable)?;
        let status = reply.status();
        let bytes = reply.bytes().await.map_err(unreachable)?;
        if bytes.len() > MAX_REPLY {
            return Err(unreachable("its reply is too long"));
        }
        let value: Value = serde_json::from_slice(&bytes).map_err(|_| unreachable(format!("it answered {status} with no JSON")))?;
        if status.is_success() {
            return Ok(value);
        }
        let code = value["error"].as_str().unwrap_or("failed");
        let message = value["message"].as_str().map(String::from).unwrap_or_else(|| format!("Kanna Cloud answered {status}"));
        Err(Failure::new(code, message))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vouches_only_for_a_passkey_made_for_its_own_key() {
        let secret = SecretKey::generate();
        let service = Service::new("https://cloud.example", secret.clone()).unwrap();
        let mut body = serde_json::json!({});
        service.vouch(&serde_json::json!({ "account": "acct-1", "removed": "Y3JlZA" }), &mut body).unwrap();
        let statement = crate::cloud_proof::way_removed_statement("acct-1", "Y3JlZA");
        assert_eq!(body["signature"], hex(&secret.sign(statement.as_bytes()).to_bytes()));
        let mut made = serde_json::json!({ "r": "00".repeat(32), "clientDataJSON": "e30", "attestationObject": "oA" });
        assert_eq!(service.vouch(&serde_json::json!({ "way": "apple:1", "at": 1 }), &mut made).unwrap_err().code, "bad_proof");
        assert!(made.get("signature").is_none());
    }

    fn vectors() -> Value {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../cloud/worker/test/vectors.json");
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    #[test]
    fn signs_as_the_worker_checks() {
        let v = vectors();
        let field = |name: &str| v[name].as_str().unwrap().to_string();
        let seed: [u8; 32] = crate::unhex(&field("seed")).unwrap().try_into().unwrap();
        let secret = SecretKey::from_bytes(&seed);
        assert_eq!(secret.public().to_string(), field("key"));
        let body = field("body");
        assert_eq!(message(&field("method"), &field("path"), &field("time"), &field("nonce"), body.as_bytes()), field("message"));
        let signed = headers(&secret, &field("method"), &field("path"), &field("time"), &field("nonce"), body.as_bytes());
        assert_eq!(signed[0], ("Kanna-Key", field("key")));
        assert_eq!(signed[3], ("Kanna-Signature", field("signature")));
    }

    #[test]
    fn only_https_or_a_local_worker() {
        assert_eq!(base("https://cloud.kanna.build/").as_deref(), Some("https://cloud.kanna.build"));
        assert_eq!(base("http://127.0.0.1:8790").as_deref(), Some("http://127.0.0.1:8790"));
        assert_eq!(base("http://localhost:8790").as_deref(), Some("http://localhost:8790"));
        assert_eq!(base("http://cloud.kanna.build"), None, "plain HTTP only to this machine");
        assert_eq!(base("https://cloud.kanna.build/v1"), None);
        assert_eq!(base("85f9@172.16.0.11:7480"), None, "a V1 pin isn't a URL");
        assert_eq!(base(""), None);
    }
}
