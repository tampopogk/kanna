use crate::unhex;
use data_encoding::BASE64URL_NOPAD;
use ring::signature::{UnparsedPublicKey, ECDSA_P256_SHA256_ASN1, ED25519};
use serde_json::Value;
use sha2::{Digest, Sha256};

pub const CHALLENGE_DOMAIN: &str = "kanna/cloud/passkey/1";
pub const WAY_DOMAIN: &str = "kanna/cloud/way/1";
pub const WAY_REMOVED_DOMAIN: &str = "kanna/cloud/way-removed/1";

const ES256: i64 = -7;
const EDDSA: i64 = -8;
const UP: u8 = 0x01;
const UV: u8 = 0x04;
const AT: u8 = 0x40;

pub struct Relying<'a> {
    pub rp_id: &'a str,
    pub origin: &'a str,
}

impl<'a> Relying<'a> {
    pub fn of(service: &'a str) -> Option<Relying<'a>> {
        let origin = service.trim_end_matches('/');
        let rest = origin.split_once("://")?.1;
        let host = match rest.rsplit_once(':') {
            Some((host, port)) if port.parse::<u16>().is_ok() => host,
            _ => rest,
        };
        Some(Relying { rp_id: host, origin })
    }
}

pub fn challenge(key: &[u8], r: &[u8], phone: bool, at: u64) -> String {
    let mut hash = Sha256::new();
    hash.update(CHALLENGE_DOMAIN.as_bytes());
    hash.update(key);
    hash.update(r);
    hash.update([u8::from(phone)]);
    hash.update(at.to_be_bytes());
    BASE64URL_NOPAD.encode(&hash.finalize())
}

pub fn way_statement(credential: &str, public_key: &str, way: &str) -> String {
    [WAY_DOMAIN, credential, public_key, way].join("\n")
}

pub fn way_removed_statement(account: &str, credential: &str) -> String {
    [WAY_REMOVED_DOMAIN, account, "passkey", credential].join("\n")
}

#[derive(Debug, PartialEq)]
enum Cbor {
    Int(i64),
    Bytes(Vec<u8>),
    Text(String),
    Array(Vec<Cbor>),
    Map(Vec<(Cbor, Cbor)>),
    Simple,
}

fn cbor(bytes: &[u8], at: &mut usize) -> Option<Cbor> {
    let first = *bytes.get(*at)?;
    *at += 1;
    let major = first >> 5;
    let minor = first & 31;
    let mut take = |n: usize| -> Option<u64> {
        let slice = bytes.get(*at..*at + n)?;
        *at += n;
        Some(slice.iter().fold(0u64, |acc, b| (acc << 8) | u64::from(*b)))
    };
    let length = match minor {
        0..=23 => u64::from(minor),
        24 => take(1)?,
        25 => take(2)?,
        26 => take(4)?,
        27 => take(8)?,
        _ => return None,
    };
    let length_usize = usize::try_from(length).ok()?;
    Some(match major {
        0 => Cbor::Int(i64::try_from(length).ok()?),
        1 => Cbor::Int(-1 - i64::try_from(length).ok()?),
        2 => {
            let slice = bytes.get(*at..*at + length_usize)?.to_vec();
            *at += length_usize;
            Cbor::Bytes(slice)
        }
        3 => {
            let slice = bytes.get(*at..*at + length_usize)?;
            *at += length_usize;
            Cbor::Text(String::from_utf8(slice.to_vec()).ok()?)
        }
        4 => Cbor::Array((0..length_usize.min(64)).map(|_| cbor(bytes, at)).collect::<Option<_>>()?),
        5 => {
            let mut entries = Vec::new();
            for _ in 0..length_usize.min(64) {
                let k = cbor(bytes, at)?;
                let v = cbor(bytes, at)?;
                entries.push((k, v));
            }
            Cbor::Map(entries)
        }
        7 if minor <= 23 => Cbor::Simple,
        _ => return None,
    })
}

fn field<'a>(map: &'a [(Cbor, Cbor)], key: &Cbor) -> Option<&'a Cbor> {
    map.iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

enum Key {
    P256(Vec<u8>),
    Ed25519(Vec<u8>),
}

fn cose_key(cose: &[u8]) -> Result<Key, &'static str> {
    let mut at = 0;
    let Some(Cbor::Map(map)) = cbor(cose, &mut at) else {
        return Err("bad_public_key");
    };
    let int = |k: i64| field(&map, &Cbor::Int(k));
    let bytes = |k: i64| match int(k) {
        Some(Cbor::Bytes(b)) if b.len() == 32 => Some(b.clone()),
        _ => None,
    };
    match (int(1), int(3), int(-1)) {
        (Some(Cbor::Int(2)), Some(Cbor::Int(ES256)), Some(Cbor::Int(1))) => {
            let (x, y) = bytes(-2).zip(bytes(-3)).ok_or("bad_public_key")?;
            Ok(Key::P256([vec![4], x, y].concat()))
        }
        (Some(Cbor::Int(1)), Some(Cbor::Int(EDDSA)), Some(Cbor::Int(6))) => Ok(Key::Ed25519(bytes(-2).ok_or("bad_public_key")?)),
        _ => Err("unsupported_algorithm"),
    }
}

fn b64(value: &Value, name: &str) -> Result<Vec<u8>, &'static str> {
    let text = value.get(name).and_then(Value::as_str).ok_or("bad_proof")?;
    BASE64URL_NOPAD.decode(text.as_bytes()).map_err(|_| "bad_proof")
}

fn check_auth(data: &[u8], relying: &Relying) -> Result<(), &'static str> {
    if data.len() < 37 || data[..32] != Sha256::digest(relying.rp_id.as_bytes())[..] {
        return Err("wrong_relying_party");
    }
    if data[32] & UP == 0 || data[32] & UV == 0 {
        return Err("not_verified");
    }
    Ok(())
}

fn check_client(client: &[u8], kind: &str, challenge: &str, relying: &Relying) -> Result<(), &'static str> {
    let client: Value = serde_json::from_slice(client).map_err(|_| "bad_proof")?;
    if client.get("type").and_then(Value::as_str) != Some(kind) {
        return Err("bad_proof");
    }
    if client.get("challenge").and_then(Value::as_str) != Some(challenge) {
        return Err("wrong_challenge");
    }
    if client.get("origin").and_then(Value::as_str) != Some(relying.origin) {
        return Err("wrong_origin");
    }
    Ok(())
}

pub fn check_passkey(proof: &Value, device_key: &str, public_key: &str, relying: &Relying) -> Result<(bool, u64), &'static str> {
    if proof.get("provider").and_then(Value::as_str) != Some("passkey") {
        return Err("bad_proof");
    }
    let phone = proof["phone"].as_bool().ok_or("bad_proof")?;
    let at = proof["at"].as_u64().ok_or("bad_proof")?;
    let key = unhex(device_key).filter(|k| k.len() == 32).ok_or("bad_proof")?;
    let r = proof.get("r").and_then(Value::as_str).and_then(unhex).filter(|r| r.len() == 32).ok_or("bad_proof")?;
    let client = b64(proof, "clientDataJSON")?;
    let data = b64(proof, "authenticatorData")?;
    let signature = b64(proof, "signature")?;
    check_client(&client, "webauthn.get", &challenge(&key, &r, phone, at), relying)?;
    check_auth(&data, relying)?;
    let cose = BASE64URL_NOPAD.decode(public_key.as_bytes()).map_err(|_| "bad_public_key")?;
    let signed = [data.as_slice(), &Sha256::digest(&client)].concat();
    let good = match cose_key(&cose)? {
        Key::P256(point) => UnparsedPublicKey::new(&ECDSA_P256_SHA256_ASN1, point).verify(&signed, &signature),
        Key::Ed25519(point) => UnparsedPublicKey::new(&ED25519, point).verify(&signed, &signature),
    };
    good.map(|()| (phone, at)).map_err(|_| "bad_signature")
}

pub struct Made {
    pub credential: String,
    pub public_key: String,
}

pub fn read_registration(client_data: &str, attestation: &str, device_key: &[u8], r: &[u8], phone: bool, at: u64, relying: &Relying) -> Result<Made, &'static str> {
    let client = BASE64URL_NOPAD.decode(client_data.as_bytes()).map_err(|_| "bad_proof")?;
    check_client(&client, "webauthn.create", &challenge(device_key, r, phone, at), relying)?;
    let object = BASE64URL_NOPAD.decode(attestation.as_bytes()).map_err(|_| "bad_proof")?;
    let mut start = 0;
    let Some(Cbor::Map(map)) = cbor(&object, &mut start) else { return Err("bad_proof") };
    let Some(Cbor::Bytes(data)) = field(&map, &Cbor::Text("authData".into())) else { return Err("bad_proof") };
    check_auth(data, relying)?;
    if data[32] & AT == 0 || data.len() < 55 {
        return Err("bad_proof");
    }
    let length = usize::from(u16::from_be_bytes([data[53], data[54]]));
    let id = data.get(55..55 + length).ok_or("bad_proof")?;
    let mut end = 55 + length;
    cbor(data, &mut end).ok_or("bad_public_key")?;
    let cose = &data[55 + length..end];
    cose_key(cose)?;
    Ok(Made { credential: BASE64URL_NOPAD.encode(id), public_key: BASE64URL_NOPAD.encode(cose) })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vectors() -> Value {
        serde_json::from_str(include_str!("../../../cloud/worker/test/passkey-vectors.json")).unwrap()
    }

    fn relying(v: &Value) -> (String, String) {
        (v["rpId"].as_str().unwrap().to_string(), v["origin"].as_str().unwrap().to_string())
    }

    #[test]
    fn checks_a_real_browsers_assertion_for_the_device_key() {
        let v = vectors();
        let (rp_id, origin) = relying(&v);
        let at = Relying { rp_id: &rp_id, origin: &origin };
        let key = v["key"].as_str().unwrap();
        let public_key = v["public_key"].as_str().unwrap();
        assert_eq!(check_passkey(&v["proof"], key, public_key, &at), Ok((v["proof"]["phone"].as_bool().unwrap(), v["proof"]["at"].as_u64().unwrap())));
        let mut moved = v["proof"].clone();
        moved["at"] = (v["proof"]["at"].as_u64().unwrap() + 1).into();
        assert_eq!(check_passkey(&moved, key, public_key, &at), Err("wrong_challenge"));
        let mut kind = v["proof"].clone();
        kind["phone"] = true.into();
        assert_eq!(check_passkey(&kind, key, public_key, &at), Err("wrong_challenge"));
        assert_eq!(check_passkey(&v["proof"], &"00".repeat(32), public_key, &at), Err("wrong_challenge"));
        let elsewhere = Relying { rp_id: "cloud.kanna.build", origin: &origin };
        assert_eq!(check_passkey(&v["proof"], key, public_key, &elsewhere), Err("wrong_relying_party"));
        let other_origin = Relying { rp_id: &rp_id, origin: "https://evil.example" };
        assert_eq!(check_passkey(&v["proof"], key, public_key, &other_origin), Err("wrong_origin"));
        let mut forged = v["proof"].clone();
        let mut sig = BASE64URL_NOPAD.decode(forged["signature"].as_str().unwrap().as_bytes()).unwrap();
        let last = sig.len() - 1;
        sig[last] ^= 1;
        forged["signature"] = Value::String(BASE64URL_NOPAD.encode(&sig));
        assert_eq!(check_passkey(&forged, key, public_key, &at), Err("bad_signature"));
    }

    #[test]
    fn reads_the_relying_party_from_the_service() {
        let r = Relying::of("https://cloud-staging.kanna.build").unwrap();
        assert_eq!((r.rp_id, r.origin), ("cloud-staging.kanna.build", "https://cloud-staging.kanna.build"));
        let r = Relying::of("http://localhost:8797/").unwrap();
        assert_eq!((r.rp_id, r.origin), ("localhost", "http://localhost:8797"));
    }

    #[test]
    fn reads_a_registration_made_for_this_device() {
        let v = vectors();
        let public_key = BASE64URL_NOPAD.decode(v["public_key"].as_str().unwrap().as_bytes()).unwrap();
        let (key, r, at) = ([7u8; 32], [9u8; 32], 1_797_000_000);
        let relying = Relying { rp_id: "localhost", origin: "http://localhost:8797" };
        let client = serde_json::json!({ "type": "webauthn.create", "challenge": challenge(&key, &r, false, at), "origin": relying.origin }).to_string();
        let mut data = Sha256::digest(b"localhost").to_vec();
        data.extend([UP | UV | AT, 0, 0, 0, 0]);
        data.extend([0u8; 16]);
        data.extend([0, 4, 1, 2, 3, 4]);
        data.extend(&public_key);
        let mut object = vec![0xa3, 0x63];
        object.extend(b"fmt");
        object.push(0x64);
        object.extend(b"none");
        object.push(0x67);
        object.extend(b"attStmt");
        object.extend([0xa0, 0x68]);
        object.extend(b"authData");
        object.extend([0x59, (data.len() >> 8) as u8, data.len() as u8]);
        object.extend(&data);
        let (client, object) = (BASE64URL_NOPAD.encode(client.as_bytes()), BASE64URL_NOPAD.encode(&object));
        let made = read_registration(&client, &object, &key, &r, false, at, &relying).unwrap();
        assert_eq!((made.credential.as_str(), made.public_key.as_str()), ("AQIDBA", v["public_key"].as_str().unwrap()));
        assert_eq!(read_registration(&client, &object, &[8u8; 32], &r, false, at, &relying).err(), Some("wrong_challenge"));
        assert_eq!(read_registration(&client, &object, &key, &r, true, at, &relying).err(), Some("wrong_challenge"));
    }

    #[test]
    fn statements_match_the_workers() {
        assert_eq!(way_statement("Y3JlZA", "a2V5", "apple:001"), "kanna/cloud/way/1\nY3JlZA\na2V5\napple:001");
        assert_eq!(way_removed_statement("acct-1", "Y3JlZA"), "kanna/cloud/way-removed/1\nacct-1\npasskey\nY3JlZA");
    }
}
