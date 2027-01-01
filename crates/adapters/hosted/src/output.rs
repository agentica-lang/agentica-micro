use std::collections::VecDeque;
use std::io::{self, BufWriter, ErrorKind, IsTerminal, Write};
use std::time::{Duration, Instant};

use micro_ports::{READER_GONE, WriteError};
use micro_vm::{Code, Diagnostic, Exit, Span, Vm};

use super::{classify, heap};

const RING: usize = 64 * 1024;
const FLUSH_TIMEOUT: Duration = Duration::from_secs(30);
const NOTICE_LIMIT: usize = 1024 * 1024;

#[derive(Clone, Copy, Default)]
struct StreamState {
    failure: Option<WriteError>,
    returned: bool,
}

impl StreamState {
    fn check(&mut self) -> Result<(), WriteError> {
        if let Some(failure) = self.failure {
            self.returned = true;
            return Err(failure);
        }
        Ok(())
    }

    fn write_stdout(
        &mut self,
        stdout: &mut BufWriter<impl Write>,
        tty: bool,
        bytes: &[u8],
    ) -> Result<(), WriteError> {
        self.check()?;
        let overflow = bytes.len() > RING - stdout.buffer().len();
        heap::host_io(|| {
            self.record(|| {
                stdout.write_all(bytes)?;
                if tty {
                    stdout.flush()?;
                }
                Ok(())
            });
        });
        if overflow || tty {
            self.check()?;
        }
        Ok(())
    }

    fn record(&mut self, write: impl FnOnce() -> io::Result<()>) {
        if self.failure.is_none() {
            self.failure = write().err().as_ref().map(classify);
        }
    }
}

pub struct StdConsole {
    stdout: BufWriter<io::Stdout>,
    tty: bool,
    line: Option<Vec<u8>>,
    notices: Notices,
    stdout_state: StreamState,
    stderr_state: StreamState,
}

impl StdConsole {
    pub fn new() -> Self {
        Self {
            stdout: BufWriter::with_capacity(RING, io::stdout()),
            line: None,
            notices: Notices::new(),
            tty: io::stdout().is_terminal(),
            stdout_state: StreamState::default(),
            stderr_state: StreamState::default(),
        }
    }

    pub fn write_stdout(&mut self, mut bytes: &[u8]) -> Result<(), WriteError> {
        if self.notices.merged {
            heap::host_io(|| self.stderr_state.record(|| self.notices.finish()));
            self.stdout_state.failure = self.stdout_state.failure.or(self.stderr_state.failure);
        }
        if let Some(line) = &mut self.line {
            self.stdout_state.check()?;
            let mut end = bytes
                .iter()
                .rposition(|&b| b == b'\n')
                .map_or(0, |at| at + 1);
            let held = if end == 0 { line.len() } else { 0 };
            if held + bytes.len() - end > RING {
                end = bytes.len();
            }
            if end > 0 {
                heap::host_io(|| {
                    self.stdout_state.record(|| {
                        let mut out = io::stdout().lock();
                        out.write_all(line)?;
                        out.write_all(&bytes[..end])?;
                        out.flush()
                    })
                });
                line.clear();
                self.stdout_state.check()?;
                bytes = &bytes[end..];
            }
            heap::host_io(|| line.extend_from_slice(bytes));
            return Ok(());
        }
        self.stdout_state
            .write_stdout(&mut self.stdout, self.tty, bytes)
    }

    #[cfg(not(any(target_family = "wasm", target_os = "android")))]
    pub(super) fn lines(&mut self) {
        self.line = Some(Vec::new());
    }

    pub(super) fn end_turn(&mut self) {
        if !self.stdout.buffer().is_empty() {
            self.drain_stdout();
        }
    }

    fn drain_stdout(&mut self) {
        heap::host_io(|| {
            self.stdout_state.record(|| {
                if let Some(line) = &mut self.line {
                    let mut out = io::stdout().lock();
                    let result = out.write_all(line).and_then(|()| out.flush());
                    line.clear();
                    return result;
                }
                self.stdout.flush()
            })
        });
        if self.notices.merged {
            let failure = self.stdout_state.failure.or(self.stderr_state.failure);
            self.stdout_state.failure = failure;
            self.stderr_state.failure = failure;
        }
    }

    pub(super) fn flush_stdout(&mut self) -> Result<(), WriteError> {
        self.drain_stdout();
        self.stdout_state.check()
    }

    pub(super) fn write_notice(&mut self, bytes: &[u8]) {
        if self.notices.merged {
            self.drain_stdout();
        }
        heap::host_io(|| self.stderr_state.record(|| self.notices.push(bytes)));
    }

    pub(super) fn write_stderr(&mut self, bytes: &[u8], newline: bool) -> Result<(), WriteError> {
        if self.notices.merged {
            self.write_stdout(bytes)?;
            if newline {
                self.write_stdout(b"\n")?;
            }
            return Ok(());
        }
        heap::host_io(|| {
            self.stderr_state.check()?;
            let total = bytes.len().saturating_add(usize::from(newline));
            if total > RING.saturating_sub(self.notices.pending.len())
                || self.notices.sink.is_none()
            {
                self.stderr_state.record(|| self.notices.finish());
                self.stderr_state.check()?;
            }
            self.stderr_state
                .record(|| self.notices.warn(bytes, newline));
            if total > RING {
                self.stderr_state.check()?;
            }
            Ok(())
        })
    }

    pub(super) fn finish(&mut self) -> OutputFailures {
        self.drain_stdout();
        self.stderr_state.record(|| self.notices.finish());
        OutputFailures {
            stdout: self.stdout_state,
            stderr: self.stderr_state,
        }
    }
}

impl Drop for StdConsole {
    fn drop(&mut self) {
        if self.line.is_some() && std::thread::panicking() {
            self.finish();
        }
    }
}

impl Default for StdConsole {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Default)]
pub(super) struct OutputFailures {
    stdout: StreamState,
    stderr: StreamState,
}

impl OutputFailures {
    fn settle(&self, exit: Exit) -> (i32, Option<Diagnostic>) {
        if let Exit::Failed(d) = exit {
            return (exit.process_code(), Some(d));
        }
        let failures = [self.stdout.failure, self.stderr.failure];
        if failures.contains(&Some(WriteError::Failed)) {
            return (1, Some(Diagnostic::new(Code::RuntimeInternal).at(Span(0))));
        }
        if exit == Exit::Code(0) && failures.contains(&Some(WriteError::Gone)) {
            return (Exit::Code(READER_GONE).process_code(), None);
        }
        (exit.process_code(), None)
    }
}

pub(super) fn report_exit(
    vm: &Vm<'_>,
    exit: Exit,
    failures: OutputFailures,
    json: bool,
    mut stderr: impl Write,
) -> i32 {
    let stderr_available = failures.stderr.failure.is_none();
    let (code, diagnostic) = failures.settle(exit);
    if stderr_available && let Some(d) = diagnostic {
        let stdout_failed = failures.stdout.failure == Some(WriteError::Failed);
        let line = if matches!(exit, Exit::Code(_))
            || (stdout_failed && failures.stdout.returned && d.code == Code::RuntimeInternal)
        {
            vm.output_failure_diagnostic(stdout_failed, json, matches!(exit, Exit::Failed(_)))
                .into()
        } else if json {
            vm.diagnostic_json(&d)
        } else {
            vm.diagnostic_text(&d)
        };
        let _ = stderr.write_all(line.as_bytes());
    }
    code
}

struct Notices {
    pending: VecDeque<u8>,
    sink: Option<Box<dyn Write + Send>>,
    merged: bool,
}

impl Notices {
    fn new() -> Self {
        Self {
            pending: VecDeque::new(),
            sink: notice_sink(),
            merged: merged_streams(),
        }
    }

    fn push(&mut self, bytes: &[u8]) -> io::Result<()> {
        if self.pending.len() < RING + NOTICE_LIMIT && self.pending.try_reserve(bytes.len()).is_ok()
        {
            self.pending.extend(bytes);
        }
        self.drain_ready()
    }

    fn warn(&mut self, bytes: &[u8], newline: bool) -> io::Result<()> {
        if self.sink.is_none() {
            let mut stderr = io::stderr().lock();
            stderr.write_all(bytes)?;
            if newline {
                stderr.write_all(b"\n")?;
            }
            return Ok(());
        }
        for chunk in bytes.chunks(RING) {
            if self.pending.len() + chunk.len() > RING {
                self.finish()?;
            }
            self.pending.extend(chunk);
            self.drain_ready()?;
        }
        if newline {
            if self.pending.len() == RING {
                self.finish()?;
            }
            self.pending.push_back(b'\n');
            self.drain_ready()?;
        }
        Ok(())
    }

    fn drain_ready(&mut self) -> io::Result<()> {
        if let Some(sink) = &mut self.sink {
            while !self.pending.is_empty() {
                let (front, _) = self.pending.as_slices();
                match sink.write(front) {
                    Ok(0) => return Err(ErrorKind::WriteZero.into()),
                    Ok(n) => {
                        self.pending.drain(..n);
                    }
                    Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                    Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                    Err(e) => return Err(e),
                }
            }
        }
        Ok(())
    }

    fn finish(&mut self) -> io::Result<()> {
        if self.pending.is_empty() {
            return Ok(());
        }
        if self.sink.is_none() {
            let mut stderr = io::stderr().lock();
            let (front, back) = self.pending.as_slices();
            stderr.write_all(front)?;
            stderr.write_all(back)?;
            self.pending.clear();
            return Ok(());
        }
        let deadline = Instant::now() + FLUSH_TIMEOUT;
        loop {
            self.drain_ready()?;
            if self.pending.is_empty() {
                return Ok(());
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                self.pending.clear();
                return Err(ErrorKind::TimedOut.into());
            }
            std::thread::sleep(remaining.min(Duration::from_millis(5)));
        }
    }
}

#[cfg(target_os = "linux")]
fn notice_sink() -> Option<Box<dyn Write + Send>> {
    use std::fs::{OpenOptions, metadata};
    use std::os::unix::fs::{FileTypeExt, OpenOptionsExt};

    const NONBLOCK: i32 = 0o4000;
    const ENXIO: i32 = 6;
    let path = "/proc/self/fd/2";
    let kind = metadata(path).ok()?.file_type();
    if kind.is_fifo() {
        match OpenOptions::new()
            .write(true)
            .custom_flags(NONBLOCK)
            .open(path)
        {
            Ok(pipe) => return Some(Box::new(pipe)),
            Err(e) if e.raw_os_error() == Some(ENXIO) => (),
            Err(_) => return None,
        }
    } else if kind.is_socket() {
        return None;
    }
    Some(Box::new(io::stderr()))
}

#[cfg(not(target_os = "linux"))]
fn notice_sink() -> Option<Box<dyn Write + Send>> {
    None
}

#[cfg(target_os = "linux")]
fn merged_streams() -> bool {
    use std::fs::metadata;
    use std::os::unix::fs::MetadataExt;

    let (Ok(out), Ok(err)) = (metadata("/proc/self/fd/1"), metadata("/proc/self/fd/2")) else {
        return false;
    };
    out.dev() == err.dev() && out.ino() == err.ino()
}

#[cfg(not(target_os = "linux"))]
fn merged_streams() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merged_writes_see_the_first_failure_from_either_stream() {
        for failure in [WriteError::Gone, WriteError::Failed] {
            let mut console = StdConsole::new();
            console.notices.merged = true;
            console.notices.sink = Some(Box::new(io::sink()));
            console.stdout_state.failure = Some(failure);
            assert_eq!(console.write_stderr(b"warning", true), Err(failure));
            let mut console = StdConsole::new();
            console.notices.merged = true;
            console.stderr_state.failure = Some(failure);
            assert_eq!(console.write_stdout(b"out"), Err(failure));
        }
    }

    #[test]
    fn a_tty_flush_failure_ends_the_current_write() {
        let mut state = StreamState::default();
        let mut stdout = BufWriter::with_capacity(RING, &mut [][..]);
        assert_eq!(
            state.write_stdout(&mut stdout, true, b"x"),
            Err(WriteError::Failed)
        );
    }

    #[test]
    fn a_notice_can_cross_the_limit_and_the_next_one_is_dropped() {
        let mut notices = Notices {
            pending: VecDeque::new(),
            sink: None,
            merged: false,
        };
        let limit = RING + NOTICE_LIMIT;
        notices.pending.resize(limit - 1, 0);
        notices.push(b"last\n").unwrap();
        notices.push(b"summary\n").unwrap();
        assert_eq!(&notices.pending.make_contiguous()[limit - 1..], b"last\n");
    }
}
