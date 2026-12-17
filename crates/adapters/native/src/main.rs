//! `agentica-micro run [--max-steps N] [--max-heap SIZE] [--json] -- prog.agcb ARGS`.
//!
//! The file is loaded and run. The exit codes are those of `vm/launch.c`: 0
//! for a normal end, 1 for a failure (stdout flushed, then the diagnostic on
//! stderr), 1 to 255 for `System.exit`, 141 for a reader that left, and 2 as
//! `agentica run` does for a file that is refused or a bad command line.
//! `--max-steps` limits the run; the program arguments are for `System.args`.

mod net;

use std::io::{self, ErrorKind, Read};
use std::num::NonZeroUsize;
use std::process::ExitCode;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread;
use std::time::Duration;

use micro_hosted::heap;
use micro_hosted::threads::{News, Threads};
use micro_hosted::{HostedHost, StdinReader, cli, run_threaded};
use micro_ports::{Clock, StdinRead};
use micro_vm::Wait;
use net::{LINGER, Sockets};

#[cfg(not(test))]
#[global_allocator]
static ALLOCATOR: heap::ThreadCounting = heap::ThreadCounting;

/// Standard input, read by a thread that reads one chunk each time the VM
/// asks, so the VM never blocks on it and nothing is taken from a pipe that
/// the program does not ask for. An end of input is a chunk like any other:
/// asked again, the thread reads again, as the C VM does on a terminal.
struct Input {
    want: Option<Sender<()>>,
    chunks: Receiver<Chunk>,
    asked: bool,
    ready: Option<Chunk>,
    held: Vec<u8>,
    used: usize,
}

enum Chunk {
    Data(Vec<u8>),
    Eof,
    Failed,
}

fn read_chunks(want: &Receiver<()>, send: &Sender<Chunk>, tell: &Sender<News>) {
    let mut stdin = io::stdin().lock();
    let mut chunk = [0; 64 * 1024];
    while want.recv().is_ok() {
        let reply = loop {
            match stdin.read(&mut chunk) {
                Ok(0) => break Chunk::Eof,
                Ok(n) => break Chunk::Data(chunk[..n].to_vec()),
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(_) => break Chunk::Failed,
            }
        };
        if send.send(reply).is_err() || tell.send(News::Stdin).is_err() {
            break;
        }
    }
}

impl Input {
    fn start(tell: Sender<News>) -> Self {
        let (want, wanted) = mpsc::channel();
        let (send, chunks) = mpsc::channel();
        let spawned = thread::Builder::new().spawn(move || read_chunks(&wanted, &send, &tell));
        Self {
            want: spawned.is_ok().then_some(want),
            chunks,
            asked: false,
            ready: spawned.is_err().then_some(Chunk::Failed),
            held: Vec::new(),
            used: 0,
        }
    }

    fn has_held(&self) -> bool {
        self.used < self.held.len()
    }

    fn ask(&mut self) {
        if !self.asked && self.ready.is_none() {
            self.asked = self.want.as_ref().is_some_and(|w| w.send(()).is_ok());
        }
    }

    fn read(&mut self, buf: &mut [u8]) -> StdinRead {
        if !self.has_held() {
            self.ask();
            let chunk = match self.ready.take() {
                Some(chunk) => chunk,
                None => match self.chunks.try_recv() {
                    Ok(chunk) => chunk,
                    Err(TryRecvError::Empty) => return StdinRead::Pending,
                    Err(TryRecvError::Disconnected) => Chunk::Failed,
                },
            };
            self.asked = false;
            match chunk {
                Chunk::Data(data) => {
                    self.held = data;
                    self.used = 0;
                }
                Chunk::Eof => return StdinRead::Eof,
                Chunk::Failed => return StdinRead::Failed,
            }
        }
        let rest = self.held.get(self.used..).unwrap_or_default();
        let n = rest.len().min(buf.len());
        buf[..n].copy_from_slice(&rest[..n]);
        self.used += n;
        if !self.has_held() {
            self.held = Vec::new();
            self.used = 0;
        }
        NonZeroUsize::new(n).map_or(StdinRead::Pending, StdinRead::Bytes)
    }

    /// Asks for a chunk. `false` when there is one to read already, whose news
    /// may be gone.
    fn must_wait(&mut self) -> bool {
        if !self.has_held() && self.ready.is_none() {
            self.ask();
            self.ready = match self.chunks.try_recv() {
                Ok(chunk) => Some(chunk),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(Chunk::Failed),
            };
        }
        !self.has_held() && self.ready.is_none()
    }
}

struct NativeInput {
    input: Option<Input>,
    tell: Option<Sender<News>>,
}

impl StdinReader for NativeInput {
    fn read_stdin(&mut self, buf: &mut [u8]) -> StdinRead {
        let Some(tell) = &self.tell else {
            return StdinRead::Eof;
        };
        let start = || Input::start(tell.clone());
        self.input.get_or_insert_with(start).read(buf)
    }
}

fn run_vm(
    links: &micro_hosted::threads::Links<Threads<(cli::Options, Vec<u8>)>>,
    options: cli::Options,
    bytes: &[u8],
    news: Receiver<News>,
    first: bool,
) -> Result<i32, String> {
    let sockets = Sockets::new(LINGER, links.machine().wake().clone(), news);
    let host = HostedHost::new(NativeInput {
        input: None,
        tell: first.then(|| sockets.teller()),
    });
    let wait = |host: &mut HostedHost<NativeInput>, wait: Wait| {
        let limit = wait
            .until_ns
            .map(|until| Duration::from_nanos(until.saturating_sub(host.now_ns())));
        let input = host.reader.input.as_mut().filter(|_| wait.stdin);
        heap::host_io(|| {
            if input.is_none_or(Input::must_wait) {
                sockets.wait(limit, wait.net);
            }
        });
    };
    run_threaded(links, options, bytes, host, &sockets, wait, || {
        let dropped = sockets.finish();
        (dropped > 0).then(|| {
            format!(
                "agentica: warning: closed sockets dropped {dropped} unsent bytes that the peer did not read in time\n"
            )
        })
    })
}

fn main() -> ExitCode {
    cli::run_cli(|mut options, bytes| {
        let args = std::mem::take(&mut options.args);
        let first_options = cli::Options {
            args,
            ..options.clone()
        };
        Threads::run(
            (options, bytes),
            micro_hosted::threads::NATIVE_LIMIT,
            None,
            |links, (options, bytes), args, news| {
                let options = cli::Options {
                    args,
                    ..options.clone()
                };
                run_vm(links, options, bytes, news, false).map(|_| ())
            },
            |_, message| eprintln!("agentica: {message}"),
            |links, (_, bytes), news| run_vm(links, first_options, bytes, news, true),
        )
    })
}
