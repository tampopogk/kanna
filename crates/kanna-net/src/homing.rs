use crate::client::local;
use crate::meter::way;
use crate::ALPN;
use iroh::endpoint::{presets, Connection, WeakConnectionHandle};
use iroh::{Endpoint, EndpointAddr, EndpointId, RelayMode, SecretKey, TransportAddr};
use std::net::SocketAddr;
use std::time::Duration;

pub const PATIENCE: Duration = Duration::from_secs(150);

const ANSWER: Duration = Duration::from_secs(5);

pub(crate) struct Home {
    pub(crate) conn: Connection,
    pub(crate) endpoint: Endpoint,
}

pub(crate) fn on_lan(conn: &Connection) -> Option<SocketAddr> {
    conn.paths().iter().find_map(|p| match p.remote_addr() {
        TransportAddr::Ip(socket) if local(socket.ip()) => Some(*socket),
        _ => None,
    })
}

async fn dial(secret: &SecretKey, key: EndpointId, addrs: Vec<SocketAddr>) -> Option<Home> {
    let mut addr = EndpointAddr::new(key);
    for socket in addrs.into_iter().filter(|a| local(a.ip())) {
        addr = addr.with_ip_addr(socket);
    }
    addr.ip_addrs().next()?;
    let endpoint = Endpoint::builder(presets::Minimal).secret_key(secret.clone()).relay_mode(RelayMode::Disabled).bind().await.ok()?;
    match tokio::time::timeout(ANSWER, endpoint.connect(addr, ALPN)).await {
        Ok(Ok(conn)) => Some(Home { conn, endpoint }),
        _ => {
            endpoint.close().await;
            None
        }
    }
}

pub(crate) async fn wait(conn: WeakConnectionHandle, secret: SecretKey, patience: Duration, addrs: impl Fn() -> Vec<SocketAddr>) -> Option<Home> {
    let key = conn.upgrade()?.remote_id();
    let look = (patience / 10).max(Duration::from_millis(50));
    let mut last_lan = None;
    let mut relayed = Duration::ZERO;
    loop {
        tokio::time::sleep(look).await;
        {
            let conn = conn.upgrade().filter(|c| c.close_reason().is_none())?;
            last_lan = on_lan(&conn).or(last_lan);
            relayed = if way(&conn) == Some("the relay") { relayed + look } else { Duration::ZERO };
        }
        if relayed < patience {
            continue;
        }
        relayed = Duration::ZERO;
        let mut known = addrs();
        known.extend(last_lan);
        known.sort();
        known.dedup();
        if let Some(home) = dial(&secret, key, known).await {
            return Some(home);
        }
    }
}
