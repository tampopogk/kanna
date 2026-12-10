use crate::node::{read_line, write_line, DIAL};
use crate::{is_key, relay_mode, Failure};
use iroh::endpoint::presets;
use iroh::{Endpoint, EndpointAddr, EndpointId, SecretKey};
use serde_json::{json, Value};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::BufReader;

pub const ALPN: &[u8] = b"kanna-cloud/1";

pub const PORT: u16 = 7480;

const MAX_REQUEST: u64 = 64 << 10;
const MAX_REPLY: u64 = 1 << 20;

#[derive(Clone, Debug, PartialEq)]
pub struct Pin {
    pub key: String,
    pub addr: String,
}

impl Pin {
    pub fn parse(text: &str) -> Option<Pin> {
        let (key, addr) = text.trim().split_once('@')?;
        let (host, port) = addr.rsplit_once(':')?;
        let fine = is_key(key) && !host.is_empty() && port.parse::<u16>().is_ok_and(|p| p != 0);
        fine.then(|| Pin { key: key.to_string(), addr: addr.to_string() })
    }
}

impl std::fmt::Display for Pin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}@{}", self.key, self.addr)
    }
}

pub fn ok(fields: Value) -> Value {
    let mut reply = json!({ "ok": true });
    if let (Some(reply), Some(fields)) = (reply.as_object_mut(), fields.as_object()) {
        reply.extend(fields.clone());
    }
    reply
}

pub fn refused(code: &str, message: impl Into<String>) -> Value {
    json!({ "ok": false, "error": { "code": code, "message": message.into() } })
}

pub type Handler = Arc<dyn Fn(&str, Value) -> Value + Send + Sync>;

pub struct Service {
    endpoint: Endpoint,
}

impl Service {
    pub async fn start(secret: SecretKey, port: u16, handler: Handler) -> Result<Service, String> {
        let endpoint = Endpoint::builder(presets::Minimal)
            .secret_key(secret)
            .alpns(vec![ALPN.to_vec()])
            .relay_mode(relay_mode())
            .bind_addr(SocketAddr::from(([0, 0, 0, 0], port)))
            .map_err(|e| format!("can't use port {port}: {e}"))?
            .bind()
            .await
            .map_err(|e| format!("can't open the service's endpoint on port {port}: {e}"))?;
        let accepting = endpoint.clone();
        tokio::spawn(async move {
            while let Some(incoming) = accepting.accept().await {
                let handler = handler.clone();
                tokio::spawn(async move {
                    let Ok(conn) = incoming.await else { return };
                    let remote = conn.remote_id().to_string();
                    while let Ok((mut send, recv)) = conn.accept_bi().await {
                        let (handler, remote) = (handler.clone(), remote.clone());
                        tokio::spawn(async move {
                            let mut recv = BufReader::new(recv);
                            let reply = match read_line(&mut recv, MAX_REQUEST).await {
                                Ok(request) => tokio::task::spawn_blocking(move || handler(&remote, request)).await.unwrap_or_else(|_| refused("failed", "the service failed on that request")),
                                Err(why) => refused("bad_request", why),
                            };
                            let _ = write_line(&mut send, &reply).await;
                            let _ = send.finish();
                            let _ = send.stopped().await;
                        });
                    }
                });
            }
        });
        Ok(Service { endpoint })
    }

    pub fn key(&self) -> String {
        self.endpoint.id().to_string()
    }

    pub fn port(&self) -> u16 {
        self.endpoint.bound_sockets().iter().find(|a| a.is_ipv4()).or(self.endpoint.bound_sockets().first()).map_or(0, |a| a.port())
    }

    pub async fn close(&self) {
        self.endpoint.close().await;
    }
}

pub async fn ask(endpoint: &Endpoint, pin: &Pin, request: &Value, wait: Duration) -> Result<Value, Failure> {
    let unreachable = |why: String| Failure::new("unreachable", format!("can't reach Kanna Cloud at {}: {why}", pin.addr));
    let id: EndpointId = pin.key.parse().map_err(|_| Failure::new("bad_request", "Kanna Cloud's pinned key isn't a key"))?;
    let mut addr = EndpointAddr::new(id);
    let found: Vec<SocketAddr> = match pin.addr.parse::<SocketAddr>() {
        Ok(socket) => vec![socket],
        Err(_) => match tokio::time::timeout(Duration::from_secs(5), tokio::net::lookup_host(pin.addr.clone())).await {
            Ok(Ok(found)) => found.collect(),
            _ => return Err(unreachable("its name doesn't resolve".into())),
        },
    };
    for socket in found {
        addr = addr.with_ip_addr(socket);
    }
    let conn = match tokio::time::timeout(DIAL, endpoint.connect(addr, ALPN)).await {
        Ok(Ok(conn)) => conn,
        Ok(Err(e)) => return Err(unreachable(e.to_string())),
        Err(_) => return Err(unreachable(format!("no answer within {}s", DIAL.as_secs()))),
    };
    let exchanged = tokio::time::timeout(wait, async {
        let (mut send, recv) = conn.open_bi().await.map_err(|e| e.to_string())?;
        write_line(&mut send, request).await?;
        let _ = send.finish();
        read_line(&mut BufReader::new(recv), MAX_REPLY).await
    })
    .await;
    conn.close(0u32.into(), b"done");
    let reply = match exchanged {
        Ok(Ok(reply)) => reply,
        Ok(Err(why)) => return Err(unreachable(why)),
        Err(_) => return Err(unreachable(format!("no reply within {}s", wait.as_secs()))),
    };
    if reply["ok"] == true {
        return Ok(reply);
    }
    Err(Failure::new(reply["error"]["code"].as_str().unwrap_or("failed"), reply["error"]["message"].as_str().unwrap_or("Kanna Cloud refused")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pin_is_a_key_and_an_address() {
        let key = SecretKey::generate().public().to_string();
        let pin = Pin::parse(&format!("{key}@172.16.0.11:7480")).unwrap();
        assert_eq!((pin.key.as_str(), pin.addr.as_str()), (key.as_str(), "172.16.0.11:7480"));
        assert_eq!(pin.to_string(), format!("{key}@172.16.0.11:7480"));
        assert!(Pin::parse(&format!("{key}@cloud.example:7480")).is_some());
        for bad in [String::new(), "abc@host:1".into(), format!("{key}@host"), format!("{key}@:7480"), format!("{key}@host:0"), format!("{key}host:7480")] {
            assert!(Pin::parse(&bad).is_none(), "{bad}");
        }
    }

    #[tokio::test]
    async fn a_request_reaches_the_service_from_the_asker_s_key_and_comes_back() {
        let handler: Handler = Arc::new(|remote, request| if request["action"] == "who" { ok(json!({ "you": remote })) } else { refused("signed_out", "who are you") });
        let service = Service::start(SecretKey::generate(), 0, handler).await.unwrap();
        let pin = Pin { key: service.key(), addr: format!("127.0.0.1:{}", service.port()) };
        let asker = Endpoint::builder(presets::Minimal).secret_key(SecretKey::generate()).relay_mode(relay_mode()).bind().await.unwrap();
        let reply = ask(&asker, &pin, &json!({ "action": "who" }), Duration::from_secs(5)).await.unwrap();
        assert_eq!(reply["you"], asker.id().to_string());
        let refusal = ask(&asker, &pin, &json!({ "action": "other" }), Duration::from_secs(5)).await.unwrap_err();
        assert_eq!(refusal.code, "signed_out");
        let impostor = Pin { key: SecretKey::generate().public().to_string(), addr: pin.addr.clone() };
        assert_eq!(ask(&asker, &impostor, &json!({ "action": "who" }), Duration::from_secs(5)).await.unwrap_err().code, "unreachable", "only the pinned key answers");
        service.close().await;
    }
}
