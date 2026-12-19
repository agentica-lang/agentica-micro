use std::cell::RefCell;
use std::collections::BTreeMap;

use micro_hosted::heap::host_io;
use micro_ports::{Endpoint, Net, NetError, NetErrorKind, NetResult, Tls, TlsClientOptions};

use crate::surface::Surface;

const CHUNK: usize = 16 * 1024;
const REPLY: usize = 512;
const LINGER_MS: u64 = 30_000;

// Operation numbers and reply layout are shared with Sockets.java.
#[repr(i32)]
#[derive(Clone, Copy)]
pub enum Op {
    Connect,
    Listen,
    Accept,
    Read,
    Write,
    Sent,
    Close,
    ConnectTls,
    Alpn,
    CloseWrite,
    CleanEof,
    Probe,
}

pub trait Bridge {
    fn finish(&self);
    fn call(&self, op: Op, id: u64, arg: u64, input: &[u8], output: &mut [u8]) -> i32;
}

pub struct Sockets<'a, B: Bridge> {
    surface: &'a Surface,
    bridge: B,
    sending: RefCell<BTreeMap<u64, usize>>,
}

impl<'a, B: Bridge> Sockets<'a, B> {
    pub fn new(surface: &'a Surface, bridge: B) -> Self {
        Self {
            surface,
            bridge,
            sending: RefCell::default(),
        }
    }

    fn call(&self, op: Op, id: u64, arg: u64, input: &[u8], output: &mut [u8]) -> NetResult<usize> {
        let result = self.bridge.call(op, id, arg, input, output);
        match result {
            -1 => Ok(None),
            n if n >= 0 => Ok(Some(n as usize)),
            n => {
                let info = &output[..output.len().min(REPLY)];
                let code = info
                    .get(..4)
                    .map(|bytes| i32::from_be_bytes(bytes.try_into().unwrap()));
                let text = info.get(4..).unwrap_or_default();
                let text = &text[..text.iter().position(|&b| b == 0).unwrap_or(text.len())];
                Err(NetError {
                    kind: match n {
                        -2 => NetErrorKind::HostNotFound,
                        -3 => NetErrorKind::Refused,
                        -4 => NetErrorKind::TimedOut,
                        -5 => NetErrorKind::Closed,
                        -7 => NetErrorKind::Tls,
                        _ => NetErrorKind::Failed,
                    },
                    code: code.filter(|&code| code != 0),
                    text: if text.is_empty() {
                        "socket operation failed".into()
                    } else {
                        String::from_utf8_lossy(text).into_owned().into()
                    },
                })
            }
        }
    }

    fn endpoint(&self, op: Op, id: u64, arg: u64, input: &[u8]) -> NetResult<Endpoint> {
        host_io(|| {
            let mut out = [0; REPLY];
            let Some(len) = self.call(op, id, arg, input, &mut out)? else {
                return Ok(None);
            };
            Ok(Some(Endpoint {
                port: u16::from_be_bytes([out[0], out[1]]),
                address: String::from_utf8_lossy(&out[2..2 + len])
                    .parse::<std::net::IpAddr>()
                    .map_or_else(|_| String::new(), |ip| ip.to_canonical().to_string()),
            }))
        })
    }
}

impl<B: Bridge> Net for Sockets<'_, B> {
    fn connect(&self, id: u64, host: &str, port: u16) -> NetResult<Endpoint> {
        self.endpoint(Op::Connect, id, port.into(), host.as_bytes())
    }

    fn listen(&self, id: u64, host: &str, port: u16) -> NetResult<Endpoint> {
        self.endpoint(Op::Listen, id, port.into(), host.as_bytes())
    }

    fn accept(&self, listener: u64, id: u64) -> NetResult<Endpoint> {
        self.endpoint(Op::Accept, listener, id, &[])
    }

    fn read(&self, id: u64, buf: &mut [u8]) -> NetResult<usize> {
        host_io(|| {
            if buf.len() >= REPLY {
                return self.call(Op::Read, id, buf.len().min(CHUNK) as u64, &[], buf);
            }
            let mut out = [0; REPLY];
            let result = self.call(Op::Read, id, buf.len() as u64, &[], &mut out)?;
            if let Some(n) = result {
                buf[..n].copy_from_slice(&out[..n]);
            }
            Ok(result)
        })
    }

    fn probe(&self, id: u64) -> NetResult<bool> {
        host_io(|| {
            self.call(Op::Probe, id, 0, &[], &mut [0; REPLY])
                .map(|state| state.map(|idle| idle != 0))
        })
    }

    fn write(&self, id: u64, bytes: &[u8]) -> NetResult<usize> {
        host_io(|| {
            let mut sending = self.sending.borrow_mut();
            if let Some(&n) = sending.get(&id) {
                let sent = self.call(Op::Sent, id, 0, &[], &mut [0; REPLY]);
                if !matches!(sent, Ok(None)) {
                    sending.remove(&id);
                }
                return sent.map(|sent| sent.map(|_| n));
            }
            let n = bytes.len().min(CHUNK);
            self.call(Op::Write, id, 0, &bytes[..n], &mut [0; REPLY])?;
            sending.insert(id, n);
            Ok(None)
        })
    }

    fn close(&self, id: u64, unsent: Vec<u8>) {
        host_io(|| {
            let copied = self.sending.borrow_mut().remove(&id).unwrap_or(0);
            // The close argument carries the deadline in ms and the copied prefix length.
            let arg = (LINGER_MS << 32) | copied.min(unsent.len()) as u64;
            self.bridge.call(Op::Close, id, arg, &unsent, &mut []);
        });
    }

    fn ready(&self) -> Option<u64> {
        host_io(|| self.surface.net_ready())
    }

    fn close_write(&self, id: u64) {
        host_io(|| {
            self.bridge
                .call(Op::CloseWrite, id, 0, &[], &mut [0; REPLY]);
        });
    }

    fn tls(&self) -> Option<&dyn Tls> {
        Some(self)
    }
}

impl<B: Bridge> Tls for Sockets<'_, B> {
    fn check_client(&self, options: &TlsClientOptions<'_>) -> Result<(), NetError> {
        if !options.ca_file.is_empty()
            || !options.cert_file.is_empty()
            || !options.key_file.is_empty()
        {
            return Err(NetError {
                kind: NetErrorKind::Tls,
                code: None,
                text: "Android has no files for ca_file, cert_file or key_file".into(),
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
        let mut input = Vec::with_capacity(
            4 + host.len()
                + options
                    .alpn
                    .iter()
                    .map(|proto| 1 + proto.len())
                    .sum::<usize>(),
        );
        input.extend_from_slice(&(host.len() as u32).to_be_bytes());
        input.extend_from_slice(host.as_bytes());
        for proto in options.alpn {
            input.push(proto.len() as u8);
            input.extend_from_slice(proto.as_bytes());
        }
        self.endpoint(Op::ConnectTls, id, port.into(), &input)
    }

    fn alpn(&self, id: u64) -> String {
        host_io(|| {
            let mut out = [0; REPLY];
            let len = self.bridge.call(Op::Alpn, id, 0, &[], &mut out);
            if len > 0 {
                String::from_utf8_lossy(&out[..len as usize]).into_owned()
            } else {
                String::new()
            }
        })
    }

    fn clean_eof(&self, id: u64) -> bool {
        host_io(|| self.bridge.call(Op::CleanEof, id, 0, &[], &mut [0; REPLY]) > 0)
    }
}

impl<B: Bridge> Drop for Sockets<'_, B> {
    fn drop(&mut self) {
        self.bridge.finish();
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;
    use crate::run::run;

    #[test]
    fn socket_news_drives_the_vm_and_empty_reads_end_it() {
        struct Peer<'a>(&'a Surface, Cell<usize>);

        impl Bridge for Peer<'_> {
            fn finish(&self) {}
            fn call(&self, op: Op, id: u64, _: u64, _: &[u8], out: &mut [u8]) -> i32 {
                if matches!(op, Op::Close) {
                    return 0;
                }
                let step = self.1.get();
                self.1.set(step + 1);
                match (op, step) {
                    (Op::Listen, 0) | (Op::Accept, 2) | (Op::Read, 4) => {
                        self.0.net_news(1, id);
                        -1
                    }
                    (Op::Listen, 1) | (Op::Accept, 3) => {
                        out[..11].copy_from_slice(b"\x9c\x40127.0.0.1");
                        9
                    }
                    (Op::Read, 5) => {
                        out[..5].copy_from_slice(b"line\n");
                        5
                    }
                    (Op::Read, 6) => 0,
                    _ => panic!("unexpected socket operation at step {step}"),
                }
            }
        }

        let surface = std::sync::Arc::new(Surface::new());
        assert!(surface.begin(1));
        surface.resize(400.0, 800.0, 800.0);
        let sockets = Sockets::new(&surface, Peer(&surface, Cell::new(0)));
        let lines = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let out = std::sync::Arc::clone(&lines);
        let program = include_bytes!("../../../../fixtures/net/joint.agcb");
        assert_eq!(
            run(
                program,
                std::sync::Arc::clone(&surface),
                Some(&sockets),
                None,
                None,
                None,
                None,
                std::sync::Arc::new(move |line| out.lock().unwrap().push(line.to_owned())),
            ),
            Ok(())
        );
        let lines = lines.lock().unwrap();
        assert_eq!(lines[0], "40000");
        assert!(lines.iter().any(|line| line.contains("line")));
        assert_eq!(sockets.bridge.1.get(), 7);
    }

    #[test]
    fn idle_probe_waits_for_the_bridge_and_keeps_input() {
        struct Peer(Cell<usize>);
        impl Bridge for Peer {
            fn finish(&self) {}
            fn call(&self, op: Op, _: u64, _: u64, _: &[u8], out: &mut [u8]) -> i32 {
                let step = self.0.get();
                self.0.set(step + 1);
                match (op, step) {
                    (Op::Probe, 0) => -1,
                    (Op::Probe, 1) => 0,
                    (Op::Read, 2) => {
                        out[0] = b'x';
                        1
                    }
                    (Op::CloseWrite, 3) | (Op::CleanEof, 4 | 5) => {
                        assert!(
                            !out.is_empty(),
                            "JNI needs an output buffer to dispatch this operation"
                        );
                        i32::from(step == 5)
                    }
                    _ => unreachable!(),
                }
            }
        }
        let surface = Surface::new();
        let sockets = Sockets::new(&surface, Peer(Cell::new(0)));
        assert_eq!(sockets.probe(1), Ok(None));
        assert_eq!(sockets.probe(1), Ok(Some(false)));
        let mut byte = [0];
        assert_eq!(sockets.read(1, &mut byte), Ok(Some(1)));
        assert_eq!(byte, *b"x");
        sockets.close_write(1);
        assert!(!sockets.clean_eof(1));
        assert!(sockets.clean_eof(1));
    }

    #[test]
    fn a_close_skips_the_chunk_already_given_to_the_writer() {
        struct Writer(Cell<bool>);
        impl Bridge for Writer {
            fn finish(&self) {
                assert!(self.0.get());
            }
            fn call(&self, op: Op, _: u64, arg: u64, input: &[u8], _: &mut [u8]) -> i32 {
                match op {
                    Op::Write => assert_eq!(input.len(), CHUNK),
                    Op::Sent => assert!(!self.0.get()),
                    Op::Close => {
                        assert_eq!(arg >> 32, 30_000);
                        assert_eq!(arg as u32, CHUNK as u32);
                        assert_eq!(&input[CHUNK..], b"tail");
                        self.0.set(true);
                    }
                    _ => unreachable!(),
                }
                -1
            }
        }
        let surface = Surface::new();
        let sockets = Sockets::new(&surface, Writer(Cell::new(false)));
        let mut bytes = vec![0; CHUNK];
        bytes.extend(b"tail");
        assert_eq!(sockets.write(1, &bytes), Ok(None));
        assert_eq!(sockets.write(1, &bytes), Ok(None));
        sockets.close(1, bytes);
    }
}
