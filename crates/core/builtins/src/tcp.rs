/// `vm/tcp.c`. The sockets are the interpreter's, so it answers these itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tcp {
    Connect,
    Listen,
    Accept,
    LocalPort,
    RemoteAddress,
    RemotePort,
    ReadLine,
    RecvBytes,
    Send,
    SendBytes,
    Write,
    WriteBytes,
    Flush,
    WriteLimit,
    Close,
    CloseListener,
}

/// Client TLS builtins handled by the interpreter's network table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tls {
    ClientContext,
    Connect,
    Alpn,
}

pub(crate) fn link(key: &str, arity: u32) -> Option<Tcp> {
    Some(match (key, arity) {
        ("TCP.connect", 3) => Tcp::Connect,
        ("TCP.listen", 2) => Tcp::Listen,
        ("TCP.accept", 2) => Tcp::Accept,
        ("TCP.local_port", 1) => Tcp::LocalPort,
        ("TCP.remote_address", 1) => Tcp::RemoteAddress,
        ("TCP.remote_port", 1) => Tcp::RemotePort,
        ("TCP.read_line", 2) => Tcp::ReadLine,
        ("TCP.recv_bytes.bytes", 2 | 3) => Tcp::RecvBytes,
        ("TCP.send", 3) => Tcp::Send,
        ("TCP.send_bytes.bytes", 3) => Tcp::SendBytes,
        ("TCP.write", 3) => Tcp::Write,
        ("TCP.write_bytes.bytes", 3) => Tcp::WriteBytes,
        ("TCP.flush", 2) => Tcp::Flush,
        ("TCP.write_limit", 2) => Tcp::WriteLimit,
        ("TCP.close", 1) => Tcp::Close,
        ("TCP.close_listener", 1) => Tcp::CloseListener,
        _ => return None,
    })
}

pub(crate) fn link_tls(key: &str, arity: u32) -> Option<Tls> {
    Some(match (key, arity) {
        ("TLS.client_context", 1) => Tls::ClientContext,
        ("TLS.connect", 4) => Tls::Connect,
        ("TLS.alpn", 1) => Tls::Alpn,
        _ => return None,
    })
}
