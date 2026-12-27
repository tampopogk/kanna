use crate::homing::{wait, PATIENCE};
use crate::meter::{RecvStream, SendStream};
use crate::node::{read_line, splice, write_line, DIAL, MAX_HEADER, MAX_LINE};
use crate::{relay_mode, Failure, Relay, ALPN, DEFAULT_PORT};
use iroh::dns::{BoxIter, DnsError, DnsResolver, Resolver, TxtRecordData};
use iroh::endpoint::{presets, Connection};
use iroh::{Endpoint, EndpointAddr, EndpointId, SecretKey};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::future::Future;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncWriteExt, BufReader};

#[derive(Clone)]
pub struct Client {
    endpoint: Endpoint,
    conns: Arc<Mutex<HashMap<String, (Connection, Option<Endpoint>)>>>,
    known: Arc<Mutex<HashMap<String, Vec<String>>>>,
    patience: Option<Duration>,
    relays: Arc<Mutex<Vec<Relay>>>,
    ports: Arc<Mutex<HashMap<(String, u16), Port>>>,
}

type Target = (Vec<String>, Option<Relay>, Value);

struct Port {
    local: u16,
    target: Arc<Mutex<Target>>,
    accepting: tokio::task::JoinHandle<()>,
    _open: tokio::sync::watch::Sender<()>,
}

type Lookup<T> = Pin<Box<dyn Future<Output = Result<BoxIter<T>, DnsError>> + Send>>;

#[derive(Debug)]
struct SystemDns;

async fn looked_up(host: String) -> Vec<IpAddr> {
    tokio::net::lookup_host((host, 0)).await.map(|found| found.map(|socket| socket.ip()).collect()).unwrap_or_default()
}

impl Resolver for SystemDns {
    fn lookup_ipv4(&self, host: String) -> Lookup<Ipv4Addr> {
        Box::pin(async move {
            let found: Vec<Ipv4Addr> = looked_up(host).await.into_iter().filter_map(|ip| if let IpAddr::V4(v4) = ip { Some(v4) } else { None }).collect();
            Ok(Box::new(found.into_iter()) as BoxIter<Ipv4Addr>)
        })
    }

    fn lookup_ipv6(&self, host: String) -> Lookup<Ipv6Addr> {
        Box::pin(async move {
            let found: Vec<Ipv6Addr> = looked_up(host).await.into_iter().filter_map(|ip| if let IpAddr::V6(v6) = ip { Some(v6) } else { None }).collect();
            Ok(Box::new(found.into_iter()) as BoxIter<Ipv6Addr>)
        })
    }

    fn lookup_txt(&self, _host: String) -> Lookup<TxtRecordData> {
        Box::pin(async { Ok(Box::new(std::iter::empty()) as BoxIter<TxtRecordData>) })
    }

    fn clear_cache(&self) {}

    fn reset(&self) -> Box<dyn Resolver> {
        Box::new(SystemDns)
    }
}

pub struct LineSend(SendStream);

pub struct LineRecv(BufReader<RecvStream>);

impl LineSend {
    pub async fn write(&mut self, line: &Value) -> Result<(), Failure> {
        write_line(&mut self.0, line).await.map_err(|e| Failure::new("unreachable", format!("lost it: {e}")))
    }
}

impl LineRecv {
    pub async fn read(&mut self) -> Result<Value, Failure> {
        read_line(&mut self.0, MAX_LINE).await.map_err(|e| Failure::new("unreachable", format!("lost it: {e}")))
    }
}

impl Client {
    pub async fn start(secret: SecretKey) -> Result<Client, String> {
        Ok(Client::with(Endpoint::builder(presets::Minimal).secret_key(secret)).await?.moving_home(PATIENCE))
    }

    pub async fn start_phone(secret: SecretKey) -> Result<Client, String> {
        Client::with(Endpoint::builder(presets::Minimal).secret_key(secret).dns_resolver(DnsResolver::custom(SystemDns))).await
    }

    pub async fn start_relay_only(secret: SecretKey) -> Result<Client, String> {
        Client::with(Endpoint::builder(presets::Minimal).secret_key(secret).clear_ip_transports()).await
    }

    async fn with(builder: iroh::endpoint::Builder) -> Result<Client, String> {
        let endpoint = builder.relay_mode(relay_mode()).bind().await.map_err(|e| format!("can't open the app's endpoint: {e}"))?;
        Ok(Client { endpoint, conns: Arc::default(), known: Arc::default(), patience: None, relays: Arc::default(), ports: Arc::default() })
    }

    pub fn moving_home(mut self, patience: Duration) -> Client {
        self.patience = Some(patience);
        self
    }

    pub fn know(&self, key: &str, addrs: &[String]) {
        self.known.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).insert(key.to_string(), addrs.to_vec());
    }

    fn move_home(&self, key: &str, conn: &Connection) {
        let Some(patience) = self.patience else { return };
        let (client, key, weak) = (self.clone(), key.to_string(), conn.weak_handle());
        tokio::spawn(async move {
            let known = || client.known.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).get(&key).map(|addrs| addrs.iter().filter_map(|a| a.parse().ok()).collect()).unwrap_or_default();
            let Some(home) = wait(weak.clone(), client.endpoint.secret_key().clone(), patience, known).await else { return };
            let old = {
                let mut conns = client.conns();
                match (conns.get(&key), weak.upgrade()) {
                    (Some((held, _)), Some(old)) if held.stable_id() == old.stable_id() => {}
                    _ => return,
                }
                conns.insert(key, (home.conn, Some(home.endpoint)))
            };
            if let Some((old, _)) = old {
                old.close(0u32.into(), b"moved to the LAN");
            }
        });
    }

    pub fn key(&self) -> String {
        self.endpoint.id().to_string()
    }

    pub fn claim(&self, device: &str, time: u64) -> Value {
        crate::app_claim::sign(self.endpoint.secret_key(), device, time)
    }

    fn conns(&self) -> std::sync::MutexGuard<'_, HashMap<String, (Connection, Option<Endpoint>)>> {
        self.conns.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    async fn connect(&self, key: &str, addrs: &[String], relay: Option<&Relay>) -> Result<(Connection, bool), Failure> {
        self.know(key, addrs);
        if let Some((conn, _)) = self.conns().get(key).filter(|(c, _)| c.close_reason().is_none()).cloned() {
            return Ok((conn, false));
        }
        let id: EndpointId = key.parse().map_err(|_| Failure::new("bad_request", format!("{key} isn't a machine's key")))?;
        let mut addr = EndpointAddr::new(id);
        for socket in resolve(addrs).await {
            addr = addr.with_ip_addr(socket);
        }
        if let Some(relay) = relay {
            let known = self.relays.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).contains(relay);
            if !known {
                self.endpoint.insert_relay(relay.url.clone(), relay.config()).await;
                self.relays.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).push(relay.clone());
            }
            addr = addr.with_relay_url(relay.url.clone());
        }
        let conn = match tokio::time::timeout(DIAL, self.endpoint.connect(addr, ALPN)).await {
            Ok(Ok(conn)) => conn,
            Ok(Err(e)) => return Err(Failure::new("unreachable", format!("can't reach it: {e}"))),
            Err(_) => return Err(Failure::new("unreachable", format!("can't reach it within {}s", DIAL.as_secs()))),
        };
        let mut conns = self.conns();
        if let Some((first, _)) = conns.get(key).filter(|(c, _)| c.close_reason().is_none()) {
            return Ok((first.clone(), false));
        }
        conns.insert(key.to_string(), (conn.clone(), None));
        drop(conns);
        self.move_home(key, &conn);
        Ok((conn, true))
    }

    pub async fn open(&self, key: &str, addrs: &[String], relay: Option<&Relay>, header: Value) -> Result<(SendStream, BufReader<RecvStream>, Value), Failure> {
        let (mut conn, mut fresh) = self.connect(key, addrs, relay).await?;
        loop {
            match open(&conn, &header).await {
                Ok(opened) => return Ok(opened),
                Err(failure) => {
                    self.conns().remove(key);
                    if fresh || failure.code != "unreachable" {
                        return Err(failure);
                    }
                    (conn, fresh) = self.connect(key, addrs, relay).await?;
                }
            }
        }
    }

    pub async fn lines(&self, key: &str, addrs: &[String], relay: Option<&Relay>, header: Value) -> Result<(LineSend, LineRecv, Value), Failure> {
        let (send, recv, ack) = self.open(key, addrs, relay, header).await?;
        Ok((LineSend(send), LineRecv(recv), ack))
    }

    pub async fn link(&self, key: &str, addrs: &[String], relay: Option<&Relay>, cert: &Value) -> Result<std::os::unix::net::UnixStream, Failure> {
        let (mut send, mut recv, _) = self.open(key, addrs, relay, json!({ "kind": "control", "cert": cert })).await?;
        let (ours, theirs) = std::os::unix::net::UnixStream::pair().map_err(|e| Failure::new("failed", e.to_string()))?;
        let ours = ours.set_nonblocking(true).and_then(|()| tokio::net::UnixStream::from_std(ours)).map_err(|e| Failure::new("failed", e.to_string()))?;
        let (mut from_app, mut to_app) = ours.into_split();
        tokio::spawn(async move {
            let inbound = async move {
                let _ = tokio::io::copy(&mut recv, &mut to_app).await;
                let _ = to_app.shutdown().await;
            };
            let outbound = async move {
                let _ = tokio::io::copy(&mut from_app, &mut send).await;
                let _ = send.finish();
            };
            tokio::select! {
                () = inbound => {}
                () = outbound => {}
            }
        });
        Ok(theirs)
    }

    fn ports(&self) -> std::sync::MutexGuard<'_, HashMap<(String, u16), Port>> {
        self.ports.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub async fn port_open(&self, key: &str, addrs: &[String], relay: Option<&Relay>, cert: &Value, port: u16) -> Result<u16, Failure> {
        if port == 0 {
            return Err(Failure::new("bad_request", "port 0 isn't a port"));
        }
        if let Some(open) = self.ports().get(&(key.to_string(), port)).filter(|p| !p.accepting.is_finished()) {
            *open.target.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = (addrs.to_vec(), relay.cloned(), cert.clone());
            return Ok(open.local);
        }
        let listener = tokio::net::TcpListener::bind((IpAddr::from([127, 0, 0, 1]), 0)).await.map_err(|e| Failure::new("failed", format!("can't listen on this Mac's loopback: {e}")))?;
        let local = listener.local_addr().map_err(|e| Failure::new("failed", e.to_string()))?.port();
        let target = Arc::new(Mutex::new((addrs.to_vec(), relay.cloned(), cert.clone())));
        let (open, closed) = tokio::sync::watch::channel(());
        let accepting = tokio::spawn({
            let (client, key, target) = (self.clone(), key.to_string(), target.clone());
            async move {
                while let Ok((tcp, _)) = listener.accept().await {
                    let _ = tcp.set_nodelay(true);
                    let (client, key, target, mut closed) = (client.clone(), key.clone(), target.clone(), closed.clone());
                    tokio::spawn(async move {
                        let (addrs, relay, cert) = target.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone();
                        let tunnel = async {
                            if let Ok((send, recv, _)) = client.open(&key, &addrs, relay.as_ref(), json!({ "kind": "port", "cert": cert, "port": port })).await {
                                splice(tcp, send, recv).await;
                            }
                        };
                        tokio::select! {
                            () = tunnel => {}
                            _ = closed.wait_for(|_| false) => {}
                        }
                    });
                }
            }
        });
        if let Some(old) = self.ports().insert((key.to_string(), port), Port { local, target, accepting, _open: open }) {
            old.accepting.abort();
        }
        Ok(local)
    }

    pub fn ports_of(&self, key: &str) -> Vec<(u16, u16)> {
        let mut open: Vec<(u16, u16)> = self.ports().iter().filter(|((k, _), p)| k == key && !p.accepting.is_finished()).map(|((_, port), p)| (*port, p.local)).collect();
        open.sort();
        open
    }

    pub fn port_close(&self, key: &str) {
        self.ports().retain(|(k, _), p| {
            if k == key {
                p.accepting.abort();
            }
            k != key
        });
    }

    pub fn path(&self, key: &str) -> Value {
        let conns = self.conns();
        let Some((conn, _)) = conns.get(key).filter(|(c, _)| c.close_reason().is_none()) else { return Value::Null };
        let paths = conn.paths();
        let Some(path) = paths.iter().find(|p| p.is_selected()) else { return Value::Null };
        let (remote, lan) = match path.remote_addr() {
            iroh::TransportAddr::Ip(socket) => (socket.to_string(), local(socket.ip())),
            other => (other.to_string(), false),
        };
        json!({ "path": if path.is_ip() { "direct" } else { "relay" }, "lan": path.is_ip() && lan, "rtt_ms": path.rtt().as_secs_f64() * 1000.0, "remote": remote })
    }

    pub fn forget(&self, key: &str) {
        if let Some((conn, _)) = self.conns().remove(key) {
            conn.close(0u32.into(), b"forgotten");
        }
    }

    pub async fn network_changed(&self) {
        self.endpoint.network_change().await;
    }

    pub async fn close(&self) {
        self.endpoint.close().await;
    }
}

async fn open(conn: &Connection, header: &Value) -> Result<(SendStream, BufReader<RecvStream>, Value), Failure> {
    let lost = |e: String| Failure::new("unreachable", format!("lost it: {e}"));
    let (send, recv) = conn.open_bi().await.map_err(|e| lost(e.to_string()))?;
    let (mut send, mut recv) = (SendStream::new(send, None), BufReader::new(RecvStream::new(recv, None)));
    write_line(&mut send, header).await.map_err(lost)?;
    let ack = read_line(&mut recv, MAX_HEADER).await.map_err(lost)?;
    if ack["ok"] != true {
        let error = &ack["error"];
        return Err(Failure::new(error["code"].as_str().unwrap_or("failed"), format!("it refused this app: {}", error["message"].as_str().unwrap_or("refused"))));
    }
    Ok((send, recv, ack))
}

async fn resolve(addrs: &[String]) -> Vec<SocketAddr> {
    let mut found = vec![];
    for addr in addrs.iter().filter(|addr| !addr.contains("://")) {
        if let Ok(socket) = addr.parse::<SocketAddr>() {
            found.push(socket);
            continue;
        }
        let named = if addr.rsplit_once(':').is_some_and(|(_, p)| p.parse::<u16>().is_ok()) { addr.clone() } else { format!("{addr}:{DEFAULT_PORT}") };
        if let Ok(Ok(addrs)) = tokio::time::timeout(Duration::from_secs(3), tokio::net::lookup_host(named)).await {
            found.extend(addrs);
        }
    }
    found
}

pub(crate) fn local(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(v4) => v4.is_private() || v4.is_loopback() || v4.is_link_local() || (v4.octets()[0] == 100 && (64..128).contains(&v4.octets()[1])),
        IpAddr::V6(v6) => v6.is_loopback() || (v6.segments()[0] & 0xfe00) == 0xfc00 || (v6.segments()[0] & 0xffc0) == 0xfe80,
    }
}
