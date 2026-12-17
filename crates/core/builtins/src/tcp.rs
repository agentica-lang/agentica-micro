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
    Close,
    CloseListener,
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
        ("TCP.close", 1) => Tcp::Close,
        ("TCP.close_listener", 1) => Tcp::CloseListener,
        _ => return None,
    })
}
