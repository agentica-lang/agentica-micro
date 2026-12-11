//! `agentica-micro run [--max-steps N] [--max-heap SIZE] [--json] -- prog.agcb ARGS`.
//!
//! The file is loaded and run. The exit codes are those of `vm/launch.c`: 0
//! for a normal end, 1 for a failure (stdout flushed, then the diagnostic on
//! stderr), 1 to 255 for `System.exit`, 141 for a reader that left, and 2 as
//! `agentica run` does for a file that is refused or a bad command line.
//! `--max-steps` limits the run; the program arguments are for `System.args`.

use std::io::{self, ErrorKind, Read};
use std::num::NonZeroUsize;
use std::process::ExitCode;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread;
use std::time::Duration;

use micro_hosted::heap;
use micro_hosted::{StdClock, StdConsole, cli, run_with};
use micro_ports::{Clock, Console, Memory, StdinRead, WriteError};

#[cfg(not(test))]
#[global_allocator]
static ALLOCATOR: heap::Counting = heap::Counting;

/// Standard output is buffered as the C VM's is, so a reader that leaves is
/// found when the buffer fills or at the end, not at the first line; a
/// terminal gets every write at once. A closed descriptor 1 (`prog >&-`) is
/// not seen: Rust reopens it on `/dev/null` before `main`.
struct Native {
    clock: StdClock,
    console: StdConsole,
    input: Option<Input>,
}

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

fn read_chunks(want: &Receiver<()>, send: &Sender<Chunk>) {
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
        if send.send(reply).is_err() {
            break;
        }
    }
}

impl Input {
    fn start() -> Self {
        let (want, wanted) = mpsc::channel();
        let (send, chunks) = mpsc::channel();
        let spawned = thread::Builder::new().spawn(move || read_chunks(&wanted, &send));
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

    /// Blocks until the answer to the last ask has come, or `limit` is up.
    fn wait(&mut self, limit: Option<Duration>) {
        if self.has_held() || self.ready.is_some() {
            return;
        }
        self.ask();
        self.ready = match limit {
            None => self.chunks.recv().ok(),
            Some(limit) => self.chunks.recv_timeout(limit).ok(),
        };
    }
}

impl Clock for Native {
    fn now_ns(&self) -> u64 {
        self.clock.now_ns()
    }

    fn wall_ms(&self) -> Option<i64> {
        self.clock.wall_ms()
    }
}

impl Memory for Native {
    fn available(&self) -> usize {
        heap::available()
    }
}

impl Console for Native {
    fn write_stdout(&mut self, bytes: &[u8]) -> Result<(), WriteError> {
        self.console.write_stdout(bytes)
    }

    fn write_stderr(&mut self, bytes: &[u8]) -> Result<(), WriteError> {
        self.console.write_stderr(bytes)
    }

    fn read_stdin(&mut self, buf: &mut [u8]) -> StdinRead {
        heap::host_io(|| self.input.get_or_insert_with(Input::start).read(buf))
    }
}

fn main() -> ExitCode {
    cli::run_cli(|options, bytes| {
        let host = Native {
            clock: StdClock::new(),
            console: StdConsole::new(),
            input: None,
        };
        run_with(
            options,
            bytes,
            host,
            |host, wait| {
                let limit = wait
                    .until_ns
                    .map(|until| Duration::from_nanos(until.saturating_sub(host.now_ns())));
                match (&mut host.input, wait.stdin) {
                    (Some(input), true) => heap::host_io(|| input.wait(limit)),
                    _ => {
                        if let Some(limit) = limit {
                            thread::sleep(limit);
                        }
                    }
                }
            },
            |host| host.console.flush(),
        )
    })
}
