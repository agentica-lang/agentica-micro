use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

use micro_ports::{Endpoint, Net, NetError, NetErrorKind, NetResult, Tls, TlsClientOptions};

use crate::{Counting, FakeHost};

/// A host that never answers.
const SILENT: &str = "10.255.255.1";
/// The bytes a connection holds while its peer does not read.
const ROOM: usize = 256 * 1024;

/// An in-memory network of one machine: a program connects to its own
/// listeners. Like an adapter with threads, it answers a connect and a write
/// on the second call. A close with input not read resets the connection.
#[derive(Default)]
pub struct FakeNet(RefCell<Loopback>);

#[derive(Default)]
struct Loopback {
    ends: Vec<End>,
    sockets: BTreeMap<u64, usize>,
    listeners: BTreeMap<u64, (u16, VecDeque<usize>)>,
    dialing: BTreeSet<u64>,
    /// Every id so far: each one names one socket or listener, once.
    used: BTreeSet<u64>,
    news: VecDeque<u64>,
    last_port: u16,
    tls: bool,
    pending_probe: bool,
    alpn: BTreeMap<u64, String>,
    tls_failing: BTreeSet<u64>,
}

/// One end of a connection. The other one is its neighbor in `ends`.
#[derive(Default)]
struct End {
    id: Option<u64>,
    input: VecDeque<u8>,
    eof: bool,
    reset: bool,
    closed: bool,
    sending: Vec<u8>,
    /// A write waits for room at the peer.
    blocked: bool,
}

fn failed(kind: NetErrorKind, code: i32, text: &'static str) -> NetError {
    NetError {
        kind,
        code: Some(code),
        text: text.into(),
    }
}

fn local(port: u16) -> Endpoint {
    Endpoint {
        address: "127.0.0.1".into(),
        port,
    }
}

impl FakeNet {
    /// A network with client TLS enabled.
    pub fn with_tls() -> Self {
        let net = Self::default();
        net.0.borrow_mut().tls = true;
        net
    }

    /// A network whose idle probe waits until the VM deadline.
    pub fn with_pending_probe() -> Self {
        let net = Self::default();
        net.0.borrow_mut().pending_probe = true;
        net
    }

    /// The sockets and listeners that the VM did not close.
    pub fn open(&self) -> usize {
        let net = self.0.borrow();
        net.sockets.len() + net.listeners.len() + net.dialing.len()
    }

    /// Moves the clock of `host`, unless the VM waits for news (`Wait::net`) and
    /// there is some.
    pub fn wait(&self, host: &mut FakeHost, wants_news: bool, until_ns: Option<u64>) {
        if !wants_news || self.0.borrow().news.is_empty() {
            host.wait_for(until_ns);
        }
    }

    fn with<T>(&self, f: impl FnOnce(&mut Loopback) -> T) -> T {
        Counting::without_limit(|| f(&mut self.0.borrow_mut()))
    }
}

impl Loopback {
    fn tell(&mut self, end: usize) {
        self.news.extend(self.ends[end].id);
    }

    fn end(&mut self, end: usize) {
        self.ends[end].closed = true;
        self.ends[end ^ 1].eof = true;
        self.ends[end ^ 1].reset = !self.ends[end].input.is_empty();
        self.tell(end ^ 1);
    }
}

impl Net for FakeNet {
    fn connect(&self, id: u64, host: &str, port: u16) -> NetResult<Endpoint> {
        self.with(|net| {
            if net.dialing.insert(id) {
                assert!(net.used.insert(id), "id {id} again");
                net.news.extend((host != SILENT).then_some(id));
                return Ok(None);
            }
            if host == SILENT {
                return Ok(None);
            }
            let mut listeners = net.listeners.iter_mut();
            let Some((&listener, (_, backlog))) = listeners.find(|(_, (p, _))| *p == port) else {
                let refused = NetErrorKind::Refused;
                return Err(failed(refused, 111, "Connection refused"));
            };
            let end = net.ends.len();
            backlog.push_back(end + 1);
            net.ends.extend([End::default(), End::default()]);
            net.ends[end].id = Some(id);
            net.dialing.remove(&id);
            net.sockets.insert(id, end);
            net.news.push_back(listener);
            Ok(Some(local(port)))
        })
    }

    fn listen(&self, id: u64, _: &str, port: u16) -> NetResult<Endpoint> {
        self.with(|net| {
            assert!(net.used.insert(id), "id {id} again");
            net.last_port += 1;
            let port = if port == 0 {
                40_000 + net.last_port
            } else {
                port
            };
            net.listeners.insert(id, (port, VecDeque::new()));
            Ok(Some(local(port)))
        })
    }

    fn accept(&self, listener: u64, id: u64) -> NetResult<Endpoint> {
        self.with(|net| {
            let (_, backlog) = net.listeners.get_mut(&listener).expect("a live listener");
            let Some(end) = backlog.pop_front() else {
                return Ok(None);
            };
            assert!(net.used.insert(id), "id {id} again");
            net.ends[end].id = Some(id);
            net.sockets.insert(id, end);
            Ok(Some(local(50_000)))
        })
    }

    fn read(&self, id: u64, buf: &mut [u8]) -> NetResult<usize> {
        assert!(!buf.is_empty(), "the Net contract: buf is not empty");
        self.with(|net| {
            let at = net.sockets[&id];
            let end = &mut net.ends[at];
            if end.input.is_empty() {
                if std::mem::take(&mut end.reset) {
                    let closed = NetErrorKind::Closed;
                    return Err(failed(closed, 104, "Connection reset by peer"));
                }
                return Ok(end.eof.then_some(0));
            }
            let count = end.input.len().min(buf.len());
            for (slot, byte) in buf.iter_mut().zip(end.input.drain(..count)) {
                *slot = byte;
            }
            if std::mem::take(&mut net.ends[at ^ 1].blocked) {
                net.tell(at ^ 1);
            }
            Ok(Some(count))
        })
    }

    fn probe(&self, id: u64) -> NetResult<bool> {
        self.with(|net| {
            let end = &net.ends[net.sockets[&id]];
            Ok((!net.pending_probe).then_some(end.input.is_empty() && !end.eof && !end.reset))
        })
    }

    fn close_write(&self, id: u64) {
        self.with(|net| {
            let at = net.sockets[&id];
            net.ends[at ^ 1].eof = true;
            net.tell(at ^ 1);
        });
    }

    fn write(&self, id: u64, bytes: &[u8]) -> NetResult<usize> {
        self.with(|net| {
            let at = net.sockets[&id];
            let sent = std::mem::take(&mut net.ends[at].sending);
            if !sent.is_empty() {
                assert!(bytes.starts_with(&sent), "the same bytes after a wait");
                return Ok(Some(sent.len()));
            }
            let peer = &mut net.ends[at ^ 1];
            if peer.closed {
                return Err(failed(NetErrorKind::Closed, 32, "Broken pipe"));
            }
            let count = bytes.len().min(ROOM.saturating_sub(peer.input.len()));
            let chunk = &bytes[..count];
            peer.input.extend(chunk);
            if chunk.is_empty() {
                net.ends[at].blocked = true;
                return Ok(None);
            }
            net.ends[at].sending = chunk.to_vec();
            net.tell(at);
            net.tell(at ^ 1);
            Ok(None)
        })
    }

    fn close(&self, id: u64, unsent: Vec<u8>) {
        self.with(|net| {
            if let Some(at) = net.sockets.remove(&id) {
                if !unsent.is_empty() && !net.ends[at ^ 1].closed {
                    let copied = std::mem::take(&mut net.ends[at].sending);
                    assert!(unsent.starts_with(&copied), "unsent from its first byte");
                    net.ends[at ^ 1].input.extend(&unsent[copied.len()..]);
                }
                net.end(at);
            } else if let Some((_, backlog)) = net.listeners.remove(&id) {
                backlog.into_iter().for_each(|end| net.end(end));
            } else {
                assert!(net.dialing.remove(&id), "socket {id} closed twice");
                net.tls_failing.remove(&id);
            }
            net.alpn.remove(&id);
        });
    }

    fn ready(&self) -> Option<u64> {
        self.with(|net| net.news.pop_front())
    }

    fn tls(&self) -> Option<&dyn Tls> {
        self.with(|net| net.tls).then_some(self)
    }
}

impl Tls for FakeNet {
    fn check_client(&self, options: &TlsClientOptions<'_>) -> Result<(), NetError> {
        if [options.ca_file, options.cert_file, options.key_file].contains(&"bad") {
            return Err(NetError {
                kind: NetErrorKind::Tls,
                code: None,
                text: "bad TLS file".into(),
            });
        }
        Ok(())
    }

    fn connect(
        &self,
        id: u64,
        host: &str,
        port: u16,
        options: &TlsClientOptions<'_>,
    ) -> NetResult<Endpoint> {
        self.with(|net| {
            if net.dialing.insert(id) {
                assert!(net.used.insert(id), "id {id} again");
                if host == "tls-fail" {
                    net.tls_failing.insert(id);
                }
                net.news.extend((host != SILENT).then_some(id));
                return Ok(None);
            }
            if host == SILENT {
                return Ok(None);
            }
            if net.tls_failing.remove(&id) {
                return Err(NetError {
                    kind: NetErrorKind::Tls,
                    code: None,
                    text: "certificate verify failed".into(),
                });
            }
            let mut listeners = net.listeners.iter_mut();
            let Some((&listener, (_, backlog))) = listeners.find(|(_, (p, _))| *p == port) else {
                return Err(failed(NetErrorKind::Refused, 111, "Connection refused"));
            };
            let end = net.ends.len();
            backlog.push_back(end + 1);
            net.ends.extend([End::default(), End::default()]);
            net.ends[end].id = Some(id);
            net.dialing.remove(&id);
            net.sockets.insert(id, end);
            if let Some(first) = options.alpn.first() {
                net.alpn.insert(id, first.clone());
            }
            net.news.push_back(listener);
            Ok(Some(local(port)))
        })
    }

    fn alpn(&self, id: u64) -> String {
        self.with(|net| net.alpn.get(&id).cloned().unwrap_or_default())
    }
}
