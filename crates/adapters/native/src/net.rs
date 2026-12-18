//! The `Net` port over blocking `std` sockets. A thread blocks in the system
//! for each lookup and connect, each direction in use of a connection, and each
//! address of a listener; it stores what it has and then tells the run. A
//! shutdown of the socket ends all but a lookup or a connect, which goes on
//! alone until the system gives it up.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::io::{self, ErrorKind, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::os::fd::OwnedFd;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender, SyncSender, TryRecvError};
use std::sync::mpsc::{channel, sync_channel};
use std::thread;
use std::time::{Duration, Instant};

use micro_hosted::{
    heap::host_io,
    threads::{News, Wake},
};
use micro_ports::{Endpoint, Net, NetError, NetErrorKind, NetResult};

const READ_CHUNK: usize = 64 * 1024;
const WRITE_CHUNK: usize = 256 * 1024;
const PORT_TRIES: usize = 8;
const EAFNOSUPPORT: i32 = 97;
/// The pause of an accept that failed for want of descriptors or memory.
const ACCEPT_RETRY: Duration = Duration::from_millis(100);

/// How long a closed socket may take to send what its write buffer held.
pub const LINGER: Duration = Duration::from_secs(30);

type Opened = (State, Endpoint);
type Accepted = (TcpStream, SocketAddr);
/// The chunks for a writing thread, and how each part of `WRITE_CHUNK` ended.
type Output = (Sender<Vec<u8>>, Receiver<io::Result<()>>);

type ReadResult = io::Result<Option<Vec<u8>>>;

struct Reader {
    requests: Sender<(usize, bool)>,
    replies: Receiver<ReadResult>,
    pending_probe: Option<bool>,
}

enum State {
    Opening(Receiver<Result<Opened, NetError>>),
    Stream(Stream),
    Listener(Listener),
}

struct Stream {
    socket: Arc<TcpStream>,
    input: Option<Reader>,
    terminal: Option<io::Error>,
    eof: bool,
    chunk: Vec<u8>,
    used: usize,
    output: Option<Output>,
    /// The length of the write under way, or 0.
    sending: usize,
}

struct Listener {
    /// The listening sockets again: a shutdown ends the `accept` of a thread.
    sockets: Vec<TcpStream>,
    accepted: Receiver<Accepted>,
}

pub struct Sockets {
    wake: Arc<Wake>,
    news: Receiver<News>,
    held: Cell<Option<u64>>,
    open: RefCell<HashMap<u64, State>>,
    linger: Duration,
    /// The bytes that closed sockets could not send.
    dropped: Arc<AtomicUsize>,
    /// Each closed socket that still sends holds the sender.
    sending: RefCell<Option<Sender<()>>>,
    sent: Receiver<()>,
}

impl Sockets {
    pub fn new(linger: Duration, wake: Arc<Wake>, news: Receiver<News>) -> Self {
        let (sending, sent) = channel();
        Self {
            wake,
            news,
            held: Cell::new(None),
            open: RefCell::default(),
            linger,
            dropped: Arc::default(),
            sending: RefCell::new(Some(sending)),
            sent,
        }
    }

    /// Waits for the closed sockets that still send, each with a limit of its
    /// own. The bytes that were dropped in the whole run.
    pub fn finish(&self) -> usize {
        self.sending.take();
        let _ = self.sent.recv();
        self.dropped.load(Relaxed)
    }

    pub fn teller(&self) -> Sender<News> {
        self.wake.sender()
    }

    /// Blocks for Link news, input, a timer or a socket the VM is waiting on.
    pub fn wait(&self, limit: Option<Duration>, net: bool) {
        if net && self.held.get().is_some() {
            return;
        }
        self.held.set(None);
        let end = limit.map(|limit| Instant::now() + limit);
        loop {
            let news = match end {
                None => self.news.recv().ok(),
                Some(end) => {
                    let left = end.saturating_duration_since(Instant::now());
                    self.news.recv_timeout(left).ok()
                }
            };
            match news {
                Some(News::Socket(id)) if net => {
                    self.held.set(Some(id));
                    return;
                }
                Some(News::Socket(_)) => {}
                Some(News::Link) => {
                    self.wake.received();
                    return;
                }
                Some(News::Stdin) | None => return,
            }
        }
    }

    fn open(
        &self,
        id: u64,
        host: &str,
        port: u16,
        work: fn(&[SocketAddr], Teller) -> io::Result<Opened>,
    ) -> NetResult<Endpoint> {
        let mut open = self.open.borrow_mut();
        let state = match open.get(&id) {
            Some(_) => open.get_mut(&id),
            None => {
                let (done, opening) = channel();
                let (host, tell) = (host.to_string(), Teller(id, self.teller()));
                start(move || {
                    let addresses = (host.as_str(), port).to_socket_addrs();
                    let result = addresses.map_err(|e| unresolved(&e)).and_then(|all| {
                        let all: Vec<_> = all.collect();
                        work(&all, tell.clone()).map_err(|e| failure(&e))
                    });
                    let _ = done.send(result);
                    tell.tell();
                })?;
                Some(open.entry(id).or_insert(State::Opening(opening)))
            }
        };
        let Some(State::Opening(opening)) = state else {
            return Err(lost());
        };
        let Some((opened, end)) = answer(opening)?.transpose()? else {
            return Ok(None);
        };
        open.insert(id, opened);
        Ok(Some(end))
    }
}

/// Names one socket to the run.
#[derive(Clone)]
struct Teller(u64, Sender<News>);

impl Teller {
    fn tell(&self) {
        let _ = self.1.send(News::Socket(self.0));
    }
}

fn start(work: impl FnOnce() + Send + 'static) -> Result<(), NetError> {
    let started = thread::Builder::new().spawn(work);
    started.map(drop).map_err(|e| failure(&e))
}

/// What a thread has sent, or `None` when it is still at work.
fn answer<T>(from: &Receiver<T>) -> NetResult<T> {
    match from.try_recv() {
        Ok(value) => Ok(Some(value)),
        Err(TryRecvError::Empty) => Ok(None),
        Err(TryRecvError::Disconnected) => Err(lost()),
    }
}

fn lost() -> NetError {
    failure(&ErrorKind::NotConnected.into())
}

fn failure(error: &io::Error) -> NetError {
    use ErrorKind::{BrokenPipe, ConnectionAborted, ConnectionReset, NotConnected};
    let mut text = error.to_string();
    if let Some(at) = text.rfind(" (os error ") {
        text.truncate(at);
    }
    NetError {
        kind: match error.kind() {
            ErrorKind::ConnectionRefused => NetErrorKind::Refused,
            ErrorKind::TimedOut => NetErrorKind::TimedOut,
            BrokenPipe | ConnectionAborted | ConnectionReset | NotConnected => NetErrorKind::Closed,
            _ => NetErrorKind::Failed,
        },
        code: error.raw_os_error(),
        text: text.into(),
    }
}

/// The words of libuv for the usual failures of `getaddrinfo`.
fn unresolved(error: &io::Error) -> NetError {
    if error.raw_os_error().is_some() {
        return failure(error);
    }
    let text = error.to_string();
    let text = text.rsplit(": ").next().unwrap_or_default();
    NetError {
        kind: NetErrorKind::HostNotFound,
        code: None,
        text: match text {
            "Name or service not known" => "unknown node or service",
            "Temporary failure in name resolution" => "temporary failure",
            "No address associated with hostname" => "no address",
            other => other,
        }
        .to_string()
        .into(),
    }
}

fn endpoint(address: SocketAddr) -> Endpoint {
    Endpoint {
        address: address.ip().to_canonical().to_string(),
        port: address.port(),
    }
}

fn stream(socket: TcpStream) -> State {
    let _ = socket.set_nodelay(true);
    State::Stream(Stream {
        socket: Arc::new(socket),
        input: None,
        terminal: None,
        eof: false,
        chunk: Vec::new(),
        used: 0,
        output: None,
        sending: 0,
    })
}

fn dial(addresses: &[SocketAddr], _: Teller) -> io::Result<Opened> {
    let socket = TcpStream::connect(addresses)?;
    // A peer that has reset the connection already has no address.
    let peer = socket.peer_addr().map_or_else(
        |_| Endpoint {
            address: String::new(),
            port: 0,
        },
        endpoint,
    );
    Ok((stream(socket), peer))
}

/// Every address of the host on one port. With port 0 the first address picks
/// it, and when another has it in use the search starts again.
fn bind(addresses: &[SocketAddr]) -> io::Result<Vec<TcpListener>> {
    let mut failed = io::Error::from(ErrorKind::AddrNotAvailable);
    'tries: for _ in 0..PORT_TRIES {
        let mut links: Vec<TcpListener> = Vec::new();
        for (n, address) in addresses.iter().enumerate() {
            if addresses[..n].contains(address) {
                continue;
            }
            let mut address = *address;
            if let Some(first) = links.first() {
                address.set_port(first.local_addr()?.port());
            }
            match TcpListener::bind(address) {
                Ok(link) => links.push(link),
                Err(e)
                    if e.kind() == ErrorKind::AddrNotAvailable
                        || e.raw_os_error() == Some(EAFNOSUPPORT) =>
                {
                    failed = e;
                }
                Err(e)
                    if e.kind() == ErrorKind::AddrInUse
                        && !links.is_empty()
                        && addresses[0].port() == 0 =>
                {
                    failed = e;
                    continue 'tries;
                }
                Err(e) => return Err(e),
            }
        }
        if !links.is_empty() {
            return Ok(links);
        }
    }
    Err(failed)
}

fn serve(addresses: &[SocketAddr], tell: Teller) -> io::Result<Opened> {
    let links = bind(addresses)?;
    let local = endpoint(links[0].local_addr()?);
    let (send, accepted) = sync_channel(1);
    let mut listener = Listener {
        sockets: Vec::new(),
        accepted,
    };
    for link in links {
        let socket = TcpStream::from(OwnedFd::from(link.try_clone()?));
        listener.sockets.push(socket);
        let (send, tell) = (send.clone(), tell.clone());
        thread::Builder::new().spawn(move || accept_all(&link, &send, &tell))?;
    }
    Ok((State::Listener(listener), local))
}

/// Takes connections ahead of the program, one in `send` and one in hand; the
/// others wait in the system. Only the shutdown of the listener ends it.
fn accept_all(link: &TcpListener, send: &SyncSender<Accepted>, tell: &Teller) {
    loop {
        match link.accept() {
            Ok(next) => {
                if send.send(next).is_err() {
                    return;
                }
                tell.tell();
            }
            Err(e) => match e.kind() {
                ErrorKind::InvalidInput => return,
                ErrorKind::Interrupted | ErrorKind::ConnectionAborted => {}
                _ => thread::sleep(ACCEPT_RETRY),
            },
        }
    }
}

fn read_input(
    mut socket: &TcpStream,
    requests: Receiver<(usize, bool)>,
    replies: Sender<ReadResult>,
    tell: Teller,
) {
    let mut chunk = [0; READ_CHUNK];
    for (size, probe) in requests {
        let timeout = probe.then_some(Duration::from_millis(1));
        let got = socket.set_read_timeout(timeout).and_then(|()| {
            loop {
                match socket.read(&mut chunk[..size]) {
                    Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                    Err(e)
                        if probe
                            && matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) =>
                    {
                        break Ok(None);
                    }
                    got => break got.map(|n| Some(chunk[..n].to_vec())),
                }
            }
        });
        if replies.send(got).is_err() {
            return;
        }
        tell.tell();
    }
}

fn write_all(
    mut socket: &TcpStream,
    chunks: &Receiver<Vec<u8>>,
    done: &Sender<io::Result<()>>,
    tell: &Teller,
) {
    for mut chunk in chunks {
        let mut at = 0;
        while !chunk.is_empty() {
            let end = chunk.len().min(at + WRITE_CHUNK);
            let sent = socket.write_all(&chunk[at..end]);
            at = end;
            if at == chunk.len() || sent.is_err() {
                // Before the news, which may bring the next chunk.
                chunk = Vec::new();
            }
            let _ = done.send(sent);
            tell.tell();
        }
    }
}

impl Stream {
    fn poll_input(&mut self, size: usize, probe: bool, tell: Teller) -> NetResult<bool> {
        if self.used < self.chunk.len() || self.eof || self.terminal.is_some() {
            return Ok(Some(false));
        }
        let reader = match &mut self.input {
            Some(reader) => reader,
            None => {
                let (requests, asks) = channel();
                let (answers, replies) = channel();
                let socket = self.socket.clone();
                start(move || read_input(&socket, asks, answers, tell))?;
                self.input.insert(Reader {
                    requests,
                    replies,
                    pending_probe: None,
                })
            }
        };
        if let Some(pending_probe) = reader.pending_probe {
            let Some(result) = answer(&reader.replies)? else {
                return Ok((probe && !pending_probe).then_some(true));
            };
            reader.pending_probe = None;
            match result {
                Ok(Some(chunk)) => {
                    self.eof = chunk.is_empty();
                    self.chunk = chunk;
                    return Ok(Some(false));
                }
                Err(error) => {
                    self.terminal = Some(error);
                    return Ok(Some(false));
                }
                Ok(None) if probe => return Ok(Some(true)),
                Ok(None) => {}
            }
        }
        reader
            .requests
            .send((size.min(READ_CHUNK), probe))
            .map_err(|_| lost())?;
        reader.pending_probe = Some(probe);
        Ok(None)
    }

    fn read(&mut self, buf: &mut [u8], tell: Teller) -> NetResult<usize> {
        if self.poll_input(buf.len(), false, tell)?.is_none() {
            return Ok(None);
        }
        if let Some(error) = &self.terminal {
            return Err(failure(error));
        }
        let rest = &self.chunk[self.used..];
        let n = rest.len().min(buf.len());
        buf[..n].copy_from_slice(&rest[..n]);
        self.used += n;
        if self.used == self.chunk.len() {
            self.chunk = Vec::new();
            self.used = 0;
        }
        Ok(Some(n))
    }

    fn write(&mut self, bytes: &[u8], tell: Teller) -> NetResult<usize> {
        let (chunks, done) = match &self.output {
            Some(output) => output,
            None => {
                let ((send, chunks), (done, dones)) = (channel(), channel());
                let socket = self.socket.clone();
                start(move || write_all(&socket, &chunks, &done, &tell))?;
                self.output.insert((send, dones))
            }
        };
        if self.sending > 0 {
            let Some(sent) = answer(done)? else {
                return Ok(None);
            };
            let count = std::mem::take(&mut self.sending);
            return sent.map(|()| Some(count)).map_err(|e| failure(&e));
        }
        let chunk = &bytes[..bytes.len().min(WRITE_CHUNK)];
        self.sending = chunk.len();
        chunks.send(chunk.to_vec()).map_err(|_| lost())?;
        Ok(None)
    }
}

impl Stream {
    /// Lets the writer send `unsent`, which starts with the write under way. A
    /// thread ends that when `limit` is up, and counts what is left.
    fn linger(
        mut self,
        mut unsent: Vec<u8>,
        limit: Duration,
        dropped: &Arc<AtomicUsize>,
        hold: Option<Sender<()>>,
    ) {
        let mut left = unsent.len();
        let under_way = std::mem::take(&mut self.sending).min(left);
        unsent.drain(..under_way);
        let lost = dropped.clone();
        let socket = self.socket.clone();
        let guard = self.output.take().map(|(chunks, done)| {
            let _ = chunks.send(unsent);
            move || {
                let end = Instant::now() + limit;
                let mut part = under_way;
                while left > 0 {
                    if part > 0 {
                        let wait = end.saturating_duration_since(Instant::now());
                        if !matches!(done.recv_timeout(wait), Ok(Ok(()))) {
                            lost.fetch_add(left, Relaxed);
                            let _ = socket.shutdown(Shutdown::Both);
                            break;
                        }
                        left -= part;
                    }
                    part = left.min(WRITE_CHUNK);
                }
                drop(hold);
            }
        });
        if guard.is_none_or(|guard| start(guard).is_err()) {
            dropped.fetch_add(left, Relaxed);
            let _ = self.socket.shutdown(Shutdown::Both);
        }
    }
}

/// Ends the threads, the last of which closes the descriptor. Only that close
/// resets the connection when input is left, so the write side is shut before it
/// only to end a write under way.
impl Drop for Stream {
    fn drop(&mut self) {
        let side = match self.sending {
            0 => Shutdown::Read,
            _ => Shutdown::Both,
        };
        let _ = self.socket.shutdown(side);
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        for socket in &self.sockets {
            let _ = socket.shutdown(Shutdown::Both);
        }
    }
}

impl Net for Sockets {
    fn connect(&self, id: u64, host: &str, port: u16) -> NetResult<Endpoint> {
        host_io(|| self.open(id, host, port, dial))
    }

    fn listen(&self, id: u64, host: &str, port: u16) -> NetResult<Endpoint> {
        host_io(|| self.open(id, host, port, serve))
    }

    fn accept(&self, listener: u64, id: u64) -> NetResult<Endpoint> {
        host_io(|| {
            let mut open = self.open.borrow_mut();
            let Some(State::Listener(listener)) = open.get(&listener) else {
                return Err(lost());
            };
            let Some(next) = answer(&listener.accepted)? else {
                return Ok(None);
            };
            let (socket, peer) = next;
            open.insert(id, stream(socket));
            Ok(Some(endpoint(peer)))
        })
    }

    fn read(&self, id: u64, buf: &mut [u8]) -> NetResult<usize> {
        host_io(|| match self.open.borrow_mut().get_mut(&id) {
            Some(State::Stream(stream)) => stream.read(buf, Teller(id, self.teller())),
            _ => Err(lost()),
        })
    }

    fn probe(&self, id: u64) -> NetResult<bool> {
        host_io(|| match self.open.borrow_mut().get_mut(&id) {
            Some(State::Stream(stream)) => stream.poll_input(1, true, Teller(id, self.teller())),
            _ => Err(lost()),
        })
    }

    fn write(&self, id: u64, bytes: &[u8]) -> NetResult<usize> {
        host_io(|| match self.open.borrow_mut().get_mut(&id) {
            Some(State::Stream(stream)) => stream.write(bytes, Teller(id, self.teller())),
            _ => Err(lost()),
        })
    }

    fn close(&self, id: u64, unsent: Vec<u8>) {
        host_io(|| {
            if let Some(State::Stream(stream)) = self.open.borrow_mut().remove(&id)
                && !unsent.is_empty()
            {
                let hold = self.sending.borrow().clone();
                let mut output = Vec::new();
                if output.try_reserve_exact(unsent.len()).is_ok() {
                    output.extend_from_slice(&unsent);
                    stream.linger(output, self.linger, &self.dropped, hold);
                } else {
                    self.dropped.fetch_add(unsent.len(), Relaxed);
                }
            }
        });
    }

    fn ready(&self) -> Option<u64> {
        let next = || {
            self.news.try_iter().find_map(|news| match news {
                News::Socket(id) => Some(id),
                News::Link => {
                    self.wake.received();
                    None
                }
                News::Stdin => None,
            })
        };
        host_io(|| self.held.take().or_else(next))
    }

    fn close_write(&self, id: u64) {
        host_io(|| {
            if let Some(State::Stream(stream)) = self.open.borrow().get(&id) {
                let _ = stream.socket.shutdown(Shutdown::Write);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_probe_does_not_wait_on_a_read_left_by_a_cancelled_task() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let State::Stream(mut stream) =
            stream(TcpStream::connect(listener.local_addr().unwrap()).unwrap())
        else {
            unreachable!();
        };
        let (mut peer, _) = listener.accept().unwrap();
        let (wake, news) = Wake::channel();
        let tell = || Teller(1, wake.sender());

        assert_eq!(stream.read(&mut [0], tell()).unwrap(), None);
        assert_eq!(stream.poll_input(1, true, tell()).unwrap(), Some(true));

        peer.write_all(b"x").unwrap();
        news.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(stream.poll_input(1, true, tell()).unwrap(), Some(false));
        let mut byte = [0];
        assert_eq!(stream.read(&mut byte, tell()).unwrap(), Some(1));
        assert_eq!(byte, *b"x");

        assert_eq!(stream.poll_input(1, true, tell()).unwrap(), None);
        news.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(stream.poll_input(1, true, tell()).unwrap(), Some(true));
    }

    #[test]
    fn a_closed_socket_drops_what_its_peer_does_not_read_in_time() {
        const UNSENT: usize = 64 * 1024 * 1024;
        let peer = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = peer.local_addr().unwrap().port();
        let (wake, news) = Wake::channel();
        let sockets = Sockets::new(Duration::from_millis(200), wake, news);
        while sockets.connect(1, "127.0.0.1", port).unwrap().is_none() {
            sockets.wait(None, true);
            assert_eq!(sockets.ready(), Some(1));
        }
        let unsent = vec![0; UNSENT];
        assert_eq!(sockets.write(1, &unsent).unwrap(), None);
        sockets.close(1, unsent);
        let dropped = sockets.finish();
        let mut got = Vec::new();
        peer.accept().unwrap().0.read_to_end(&mut got).unwrap();
        // The part that was under way counts as dropped.
        assert!(dropped > 0 && (UNSENT..=UNSENT + WRITE_CHUNK).contains(&(got.len() + dropped)));
    }
}
