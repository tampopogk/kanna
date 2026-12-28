use crate::client::local;
use iroh::endpoint::{Connection, PathEvent, PathId, PathStats, WeakConnectionHandle};
use iroh::TransportAddr;
use n0_future::StreamExt;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::task::{Context, Poll};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

pub const TRAFFIC: &[&str] = &["other", "app", "control", "sync", "job", "transfer", "file", "port", "phone", "pair"];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bytes {
    pub relayed: u64,
    pub direct: u64,
}

impl Bytes {
    fn total(self) -> u64 {
        self.relayed + self.direct
    }

    fn since(self, before: Bytes) -> Bytes {
        Bytes { relayed: self.relayed.saturating_sub(before.relayed), direct: self.direct.saturating_sub(before.direct) }
    }
}

impl std::ops::AddAssign for Bytes {
    fn add_assign(&mut self, more: Bytes) {
        self.relayed += more.relayed;
        self.direct += more.direct;
    }
}

pub type Traffic = BTreeMap<(String, String), Bytes>;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn share(moved: Bytes, carried: &[u64]) -> Vec<Bytes> {
    let sum: u128 = carried.iter().map(|n| u128::from(*n)).sum();
    let mut left = moved;
    let mut out: Vec<Bytes> = carried
        .iter()
        .map(|n| {
            let part = |of: u64| if sum == 0 { 0 } else { (u128::from(of) * u128::from(*n) / sum) as u64 };
            let bytes = Bytes { relayed: part(moved.relayed), direct: part(moved.direct) };
            left = left.since(bytes);
            bytes
        })
        .collect();
    let most = (0..carried.len()).max_by_key(|i| (carried[*i], usize::MAX - i)).unwrap_or(0);
    if let Some(bytes) = out.get_mut(most) {
        *bytes += left;
    }
    out
}

#[derive(Default)]
struct Paths {
    open: HashMap<PathId, Bytes>,
    gone: HashSet<PathId>,
    seen: Bytes,
    closed: Bytes,
    counted: Bytes,
}

pub struct Meter {
    peer: OnceLock<String>,
    carried: Mutex<Vec<u64>>,
    paths: Mutex<Paths>,
}

impl Meter {
    pub(crate) fn new() -> Arc<Meter> {
        Arc::new(Meter { peer: OnceLock::new(), carried: Mutex::new(vec![0; TRAFFIC.len()]), paths: Mutex::default() })
    }

    pub(crate) fn belongs_to(&self, peer: &str) {
        let _ = self.peer.set(peer.to_string());
    }

    fn see(&self, conn: &Connection) {
        let mut paths = lock(&self.paths);
        for path in conn.paths().iter() {
            if !paths.gone.contains(&path.id()) {
                paths.open.insert(path.id(), moved(path.remote_addr(), &path.stats()));
            }
        }
        paths.sum();
    }

    fn close(&self, id: PathId, addr: &TransportAddr, stats: &PathStats) {
        let mut paths = lock(&self.paths);
        paths.open.remove(&id);
        if !paths.gone.insert(id) {
            return;
        }
        paths.closed += moved(addr, stats);
        paths.sum();
    }

    pub(crate) fn take(&self, into: &mut Traffic) {
        let Some(peer) = self.peer.get() else { return };
        let mut paths = lock(&self.paths);
        let fresh = paths.seen.since(paths.counted);
        if fresh.total() == 0 {
            return;
        }
        paths.counted = paths.seen;
        let carried = std::mem::replace(&mut *lock(&self.carried), vec![0; TRAFFIC.len()]);
        for (kind, bytes) in TRAFFIC.iter().zip(share(fresh, &carried)).filter(|(_, bytes)| bytes.total() > 0) {
            *into.entry((peer.clone(), kind.to_string())).or_default() += bytes;
        }
    }
}

impl Paths {
    fn sum(&mut self) {
        let mut seen = self.closed;
        for bytes in self.open.values() {
            seen += *bytes;
        }
        self.seen = Bytes { relayed: seen.relayed.max(self.seen.relayed), direct: seen.direct.max(self.seen.direct) };
    }
}

fn moved(addr: &TransportAddr, stats: &PathStats) -> Bytes {
    let bytes = stats.udp_tx.bytes + stats.udp_rx.bytes;
    match addr {
        TransportAddr::Relay(_) => Bytes { relayed: bytes, direct: 0 },
        _ => Bytes { relayed: 0, direct: bytes },
    }
}

pub(crate) fn way(conn: &Connection) -> Option<&'static str> {
    conn.paths().iter().find(|p| p.is_selected()).map(|p| match p.remote_addr() {
        TransportAddr::Ip(socket) if local(socket.ip()) => "the LAN",
        TransportAddr::Ip(_) => "a direct path",
        _ => "the relay",
    })
}

pub(crate) async fn follow(meter: Arc<Meter>, conn: WeakConnectionHandle, changed: impl Fn(&str, Option<&'static str>, &'static str)) {
    let Some(mut events) = conn.upgrade().map(|conn| conn.path_events()) else { return };
    let mut every = tokio::time::interval(std::time::Duration::from_secs(5));
    let mut last = None;
    loop {
        tokio::select! {
            event = events.next() => match event {
                None => break,
                Some(PathEvent::Closed { id, remote_addr, last_stats, .. }) => meter.close(id, &remote_addr, &last_stats),
                Some(_) => {}
            },
            _ = every.tick() => {}
        }
        let Some(conn) = conn.upgrade() else { continue };
        meter.see(&conn);
        if let (Some(now), Some(peer)) = (way(&conn), meter.peer.get()) {
            if last != Some(now) {
                changed(peer, last, now);
                last = Some(now);
            }
        }
    }
}

pub(crate) struct Tap {
    meter: Arc<Meter>,
    kind: AtomicUsize,
}

impl Tap {
    pub(crate) fn new(meter: Arc<Meter>, kind: &str) -> Arc<Tap> {
        let tap = Tap { meter, kind: AtomicUsize::new(0) };
        tap.carries(kind);
        Arc::new(tap)
    }

    pub(crate) fn carries(&self, kind: &str) {
        self.kind.store(TRAFFIC.iter().position(|k| *k == kind).unwrap_or(0), Ordering::Relaxed);
    }

    fn count(&self, bytes: usize) {
        lock(&self.meter.carried)[self.kind.load(Ordering::Relaxed)] += bytes as u64;
    }
}

pub struct SendStream {
    inner: iroh::endpoint::SendStream,
    tap: Option<Arc<Tap>>,
}

impl SendStream {
    pub(crate) fn new(inner: iroh::endpoint::SendStream, tap: Option<Arc<Tap>>) -> SendStream {
        SendStream { inner, tap }
    }

    pub(crate) fn carries(&self, kind: &str) {
        if let Some(tap) = &self.tap {
            tap.carries(kind);
        }
    }

    pub(crate) fn finish(&mut self) -> Result<(), iroh::endpoint::ClosedStream> {
        self.inner.finish()
    }
}

impl AsyncWrite for SendStream {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<io::Result<usize>> {
        let wrote = AsyncWrite::poll_write(Pin::new(&mut self.inner), cx, buf);
        if let (Poll::Ready(Ok(n)), Some(tap)) = (&wrote, &self.tap) {
            tap.count(*n);
        }
        wrote
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        AsyncWrite::poll_flush(Pin::new(&mut self.inner), cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        AsyncWrite::poll_shutdown(Pin::new(&mut self.inner), cx)
    }
}

pub struct RecvStream {
    inner: iroh::endpoint::RecvStream,
    tap: Option<Arc<Tap>>,
}

impl RecvStream {
    pub(crate) fn new(inner: iroh::endpoint::RecvStream, tap: Option<Arc<Tap>>) -> RecvStream {
        RecvStream { inner, tap }
    }
}

impl AsyncRead for RecvStream {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        let before = buf.filled().len();
        let read = AsyncRead::poll_read(Pin::new(&mut self.inner), cx, buf);
        if let (Poll::Ready(Ok(())), Some(tap)) = (&read, &self.tap) {
            tap.count(buf.filled().len() - before);
        }
        read
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_connections_bytes_are_shared_by_what_its_streams_carried_and_none_are_lost() {
        let moved = Bytes { relayed: 1001, direct: 10 };
        let shared = share(moved, &[0, 300, 100]);
        assert_eq!(shared[0], Bytes::default());
        assert!(shared[1].relayed > shared[2].relayed * 2);
        assert_eq!(shared.iter().map(|b| b.relayed).sum::<u64>(), 1001);
        assert_eq!(shared.iter().map(|b| b.direct).sum::<u64>(), 10);
        assert_eq!(share(moved, &[0, 0])[0], moved, "keepalives with no stream are other");
    }

    #[test]
    fn a_meter_gives_each_byte_once_and_only_when_its_peer_is_known() {
        let meter = Meter::new();
        let mut out = Traffic::new();
        lock(&meter.paths).seen = Bytes { relayed: 50, direct: 0 };
        meter.take(&mut out);
        assert!(out.is_empty());
        meter.belongs_to("k1");
        let tap = Tap::new(meter.clone(), "control");
        tap.carries("app");
        tap.count(5);
        meter.take(&mut out);
        meter.take(&mut out);
        assert_eq!(out, Traffic::from([(("k1".to_string(), "app".to_string()), Bytes { relayed: 50, direct: 0 })]));
    }
}
