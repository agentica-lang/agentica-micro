use micro_ports::{Clock, Console, StdinRead};

/// An in-memory host. Time moves only when a test moves it, so no test sleeps.
#[derive(Default)]
pub struct FakeHost {
    now_ns: u64,
    stdin: Vec<u8>,
    stdin_pos: usize,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

impl FakeHost {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_stdin(mut self, bytes: &[u8]) -> Self {
        self.stdin = bytes.to_vec();
        self
    }

    pub fn advance_to(&mut self, ns: u64) {
        self.now_ns = self.now_ns.max(ns);
    }

    pub fn stdout(&self) -> &[u8] {
        &self.stdout
    }

    pub fn stderr(&self) -> &[u8] {
        &self.stderr
    }
}

impl Clock for FakeHost {
    fn now_ns(&self) -> u64 {
        self.now_ns
    }
}

impl Console for FakeHost {
    fn write_stdout(&mut self, bytes: &[u8]) {
        self.stdout.extend_from_slice(bytes);
    }

    fn write_stderr(&mut self, bytes: &[u8]) {
        self.stderr.extend_from_slice(bytes);
    }

    fn read_stdin(&mut self, buf: &mut [u8]) -> StdinRead {
        let left = &self.stdin[self.stdin_pos..];
        if left.is_empty() {
            return StdinRead::Eof;
        }
        let n = left.len().min(buf.len());
        buf[..n].copy_from_slice(&left[..n]);
        self.stdin_pos += n;
        StdinRead::Bytes(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_moves_only_when_told_and_never_back() {
        let mut host = FakeHost::new();
        assert_eq!(host.now_ns(), 0);
        host.advance_to(5);
        host.advance_to(3);
        assert_eq!(host.now_ns(), 5);
    }

    #[test]
    fn captures_output_and_serves_stdin_then_eof() {
        let mut host = FakeHost::new().with_stdin(b"ab");
        host.write_stdout(b"out");
        host.write_stderr(b"err");
        assert_eq!((host.stdout(), host.stderr()), (&b"out"[..], &b"err"[..]));
        let mut buf = [0u8; 8];
        assert!(matches!(host.read_stdin(&mut buf), StdinRead::Bytes(2)));
        assert!(matches!(host.read_stdin(&mut buf), StdinRead::Eof));
    }
}
