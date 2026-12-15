use crate::{hex, Failure};
use iroh::SecretKey;
use serde_json::{json, Value};

pub const DOMAIN: &str = "kanna/cloud/1/app";
pub const MAX: usize = 8;
pub const DAYS: u64 = 30;

pub fn text(app: &str, device: &str, time: u64) -> String {
    [DOMAIN, app, device, &time.to_string()].join("\n")
}

pub fn sign(secret: &SecretKey, device: &str, time: u64) -> Value {
    let key = secret.public().to_string();
    let signature = hex(&secret.sign(text(&key, device, time).as_bytes()).to_bytes());
    json!({ "key": key, "time": time, "signature": signature })
}

pub fn check(claim: &Value, device: &str) -> Result<(String, u64), Failure> {
    let bad = || Failure::new("bad_request", "an app's claim is {key, time, signature}, signed by the app's key for this machine");
    let (Some(key), Some(time), Some(signature)) = (claim["key"].as_str().filter(|k| crate::is_key(k)), claim["time"].as_u64(), claim["signature"].as_str()) else { return Err(bad()) };
    if key == device {
        return Err(bad());
    }
    crate::log::verify(key, signature, text(key, device, time).as_bytes()).map_err(|_| Failure::new("app_unproven", "the app's key hasn't signed for this machine"))?;
    Ok((key.to_string(), time))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vectors() -> Value {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../cloud/worker/test/app-vectors.json");
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    #[test]
    fn signs_as_the_worker_checks() {
        let v = vectors();
        let field = |name: &str| v[name].as_str().unwrap().to_string();
        let seed: [u8; 32] = crate::unhex(&field("seed")).unwrap().try_into().unwrap();
        let secret = SecretKey::from_bytes(&seed);
        let time = v["time"].as_u64().unwrap();
        assert_eq!(text(&field("key"), &field("device"), time), field("message"));
        let claim = sign(&secret, &field("device"), time);
        assert_eq!(claim, json!({ "key": field("key"), "time": time, "signature": field("signature") }));
        assert_eq!(check(&claim, &field("device")).unwrap(), (field("key"), time));
    }

    #[test]
    fn a_claim_is_for_one_device_at_one_time_by_one_key() {
        let (app, other) = (SecretKey::from_bytes(&[7; 32]), SecretKey::from_bytes(&[8; 32]));
        let (device, elsewhere) = (SecretKey::from_bytes(&[9; 32]).public().to_string(), SecretKey::from_bytes(&[10; 32]).public().to_string());
        let claim = sign(&app, &device, 1_765_400_000);
        assert!(check(&claim, &device).is_ok());
        assert_eq!(check(&claim, &elsewhere).unwrap_err().code, "app_unproven", "another device can't report it");
        let mut redated = claim.clone();
        redated["time"] = json!(1_765_400_001u64);
        assert_eq!(check(&redated, &device).unwrap_err().code, "app_unproven", "the time is signed");
        let mut renamed = claim.clone();
        renamed["key"] = json!(other.public().to_string());
        assert_eq!(check(&renamed, &device).unwrap_err().code, "app_unproven", "the key is signed");
        assert_eq!(check(&json!({ "key": app.public().to_string() }), &device).unwrap_err().code, "bad_request");
        assert_eq!(check(&sign(&app, &app.public().to_string(), 1), &app.public().to_string()).unwrap_err().code, "bad_request", "a device isn't its own app");
    }
}
