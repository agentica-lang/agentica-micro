//! Pure HTTP/1.1 client wire encoder, response head parser, and chunked body
//! state machine (`vm/http_wire.c`, `vm/http_fields.c`, `vm/http_pico.c`,
//! `vm/http_body.c`). No I/O, no host, no interpreter state.

use alloc::collections::TryReserveError;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

pub const MAX_LINE: usize = 8192;
pub const MAX_BLOCK: usize = 65536;
pub const MAX_HEADERS: usize = 100;
pub const MAX_HEAD: usize = MAX_LINE + 4 + MAX_BLOCK;
const MAX_TRAILER_NAME: usize = 24;

pub const CHUNK_FIELDS: &[&str] = &[
    "done",
    "next",
    "runs",
    "state",
    "remaining",
    "size",
    "line",
    "block",
    "count",
    "name",
    "name_length",
    "total",
    "limit",
];

pub const HEADER_FIELDS: &[&str] = &["name", "value"];

pub const RESPONSE_HEAD_FIELDS: &[&str] = &[
    "status",
    "headers",
    "length",
    "chunked",
    "until_close",
    "closes",
    "buffered",
    "ended",
];

/// Client `HttpWire` builtins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Http {
    EncodeRequest,
    ReadResponse,
    Chunked,
    Chunk,
    ChunkRead,
    CleanEof,
    CloseWrite,
    ConnectContext,
    Idle,
}

impl Http {
    pub const fn needs_net(self) -> bool {
        !matches!(
            self,
            Self::EncodeRequest | Self::Chunked | Self::Chunk | Self::ChunkRead
        )
    }
}

pub(crate) fn link(key: &str, arity: u32) -> Option<Http> {
    Some(match (key, arity) {
        ("HttpWire.encode_request", 8) => Http::EncodeRequest,
        ("HttpWire.read_response", 4) => Http::ReadResponse,
        ("HttpWire.chunked", 1) => Http::Chunked,
        ("HttpWire.chunk.bytes", 3) => Http::Chunk,
        ("HttpWire.chunk_read", 2) => Http::ChunkRead,
        ("HttpWire.clean_eof?", 1) => Http::CleanEof,
        ("HttpWire.close_write", 1) => Http::CloseWrite,
        ("HttpWire.connect_context", 4) => Http::ConnectContext,
        ("HttpWire.idle?", 2) => Http::Idle,
        _ => return None,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HttpError {
    Head,
    BareLf,
    LineTooLong,
    BlockTooLarge,
    TooManyHeaders,
    Version,
    ObsFold,
    Header,
    Status,
    Upgrade,
    Ambiguous,
    Length,
    Transfer,
    TooLarge,
    Chunk,
    ChunkEnd,
    Trailer,
}

impl HttpError {
    pub const fn code(self) -> i64 {
        match self {
            Self::Head
            | Self::BareLf
            | Self::ObsFold
            | Self::Header
            | Self::Status
            | Self::Upgrade
            | Self::Ambiguous
            | Self::Length
            | Self::Chunk
            | Self::ChunkEnd
            | Self::Trailer => 400,
            Self::TooLarge => 413,
            Self::LineTooLong | Self::BlockTooLarge | Self::TooManyHeaders => 431,
            Self::Transfer => 501,
            Self::Version => 505,
        }
    }

    pub const fn text(self) -> &'static str {
        match self {
            Self::Head => "invalid HTTP head",
            Self::BareLf => "HTTP requires CRLF",
            Self::LineTooLong => "HTTP line is too large",
            Self::BlockTooLarge => "HTTP headers are too large",
            Self::TooManyHeaders => "too many HTTP headers",
            Self::Version => "HTTP version is unsupported",
            Self::ObsFold => "folded HTTP header lines are not allowed",
            Self::Header => "invalid HTTP header",
            Self::Status => "invalid response status",
            Self::Upgrade => "protocol upgrades are unsupported",
            Self::Ambiguous => "ambiguous HTTP body framing",
            Self::Length => "invalid content length",
            Self::Transfer => "unsupported transfer encoding",
            Self::TooLarge => "body exceeds max_body_bytes",
            Self::Chunk => "invalid chunk size",
            Self::ChunkEnd => "invalid chunk terminator",
            Self::Trailer => "invalid trailer",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Frame {
    Length,
    Chunked,
    Close,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeaderField<'a> {
    pub name: &'a [u8],
    pub value: &'a [u8],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResponseHead<'a> {
    pub minor: u8,
    pub status: i64,
    pub frame: Frame,
    pub length: u64,
    pub fields: Vec<HeaderField<'a>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeadParse<'a> {
    Ok { used: usize, head: ResponseHead<'a> },
    Incomplete,
    Error(HttpError),
}

pub const fn is_token_byte(c: u8) -> bool {
    c.is_ascii_alphanumeric()
        || matches!(
            c,
            b'!' | b'#'
                | b'$'
                | b'%'
                | b'&'
                | b'\''
                | b'*'
                | b'+'
                | b'-'
                | b'.'
                | b'^'
                | b'_'
                | b'`'
                | b'|'
                | b'~'
        )
}

pub fn is_token(s: &[u8]) -> bool {
    !s.is_empty() && s.iter().copied().all(is_token_byte)
}

pub const fn is_value_byte(c: u8) -> bool {
    c == b'\t' || (c >= 32 && c != 127)
}

pub fn named(name: &[u8], lower: &[u8]) -> bool {
    name.len() == lower.len()
        && name
            .iter()
            .zip(lower.iter())
            .all(|(a, b)| a.to_ascii_lowercase() == *b)
}

pub fn trim_ows(mut s: &[u8]) -> &[u8] {
    while let Some((&first, rest)) = s.split_first() {
        if first == b' ' || first == b'\t' {
            s = rest;
        } else {
            break;
        }
    }
    while let Some((&last, rest)) = s.split_last() {
        if last == b' ' || last == b'\t' {
            s = rest;
        } else {
            break;
        }
    }
    s
}

/// Decodes a Latin-1 byte slice into a UTF-8 `String`.
#[allow(clippy::disallowed_methods, reason = "exact capacity reserved")]
pub fn latin1_to_string(data: &[u8]) -> Result<String, TryReserveError> {
    let extra = data.iter().filter(|&&b| b >= 0x80).count();
    let mut out = String::new();
    out.try_reserve_exact(data.len().saturating_add(extra))?;
    for &b in data {
        out.push(char::from(b));
    }
    Ok(out)
}

/// Lowercases an ASCII header name into a `String`.
#[allow(clippy::disallowed_methods, reason = "exact capacity reserved")]
pub fn lower_name_to_string(data: &[u8]) -> Result<String, TryReserveError> {
    let mut out = String::new();
    out.try_reserve_exact(data.len())?;
    for &b in data {
        out.push(char::from(b.to_ascii_lowercase()));
    }
    Ok(out)
}

enum LineScan<'a> {
    Line { slice: &'a [u8], next: usize },
    Incomplete,
    Error(HttpError),
}

fn next_line(buf: &[u8], from: usize) -> LineScan<'_> {
    let rest = buf.get(from..).unwrap_or_default();
    let Some(rel_lf) = rest.iter().position(|&b| b == b'\n') else {
        return if rest.len() > MAX_LINE.saturating_add(1) {
            LineScan::Error(HttpError::LineTooLong)
        } else {
            LineScan::Incomplete
        };
    };
    let at = from.saturating_add(rel_lf);
    if rel_lf == 0 || buf.get(at.saturating_sub(1)) != Some(&b'\r') {
        return LineScan::Error(HttpError::BareLf);
    }
    let slice = buf.get(from..at.saturating_sub(1)).unwrap_or_default();
    if slice.len() > MAX_LINE {
        return LineScan::Error(HttpError::LineTooLong);
    }
    LineScan::Line {
        slice,
        next: at.saturating_add(1),
    }
}

#[derive(Default)]
pub struct ResponseScan {
    scanned: usize,
    line_start: usize,
    block_start: usize,
    count: usize,
}

impl ResponseScan {
    pub fn scanned(&self) -> usize {
        self.scanned
    }

    pub fn allowance(&self) -> usize {
        let line = self.line_start.saturating_add(MAX_LINE).saturating_add(2);
        let block = if self.block_start == 0 {
            MAX_HEAD
        } else {
            self.block_start.saturating_add(MAX_BLOCK).saturating_add(1)
        };
        line.min(block).saturating_sub(self.scanned)
    }

    pub fn advance(&mut self, buf: &[u8]) -> Result<bool, HttpError> {
        for &byte in buf.get(self.scanned..).unwrap_or_default() {
            self.scanned = self.scanned.saturating_add(1);
            let line_len = self.scanned.saturating_sub(self.line_start);
            if byte == b'\n'
                && (line_len < 2 || buf.get(self.scanned.saturating_sub(2)) != Some(&b'\r'))
            {
                return Err(HttpError::BareLf);
            }
            if self.block_start != 0 && self.scanned.saturating_sub(self.block_start) > MAX_BLOCK {
                return Err(HttpError::BlockTooLarge);
            }
            if byte == b'\n' {
                if line_len > MAX_LINE.saturating_add(2) {
                    return Err(HttpError::LineTooLong);
                }
                if self.block_start == 0 {
                    let line = buf
                        .get(..self.scanned.saturating_sub(2))
                        .unwrap_or_default();
                    parse_response_line(line)?;
                    self.block_start = self.scanned;
                } else if line_len == 2 {
                    return Ok(true);
                } else {
                    self.count = self.count.saturating_add(1);
                    if self.count > MAX_HEADERS {
                        return Err(HttpError::TooManyHeaders);
                    }
                }
                self.line_start = self.scanned;
            }
            if self.allowance() == 0 {
                return Err(HttpError::LineTooLong);
            }
        }
        Ok(false)
    }
}

fn version_shape(v: &[u8]) -> bool {
    v.len() > 5
        && v.starts_with(b"HTTP/")
        && v.get(5..)
            .is_some_and(|rest| rest.iter().all(|&b| b == b'.' || b.is_ascii_digit()))
}

fn parse_response_line(line: &[u8]) -> Result<(u8, i64), HttpError> {
    let ver_end = line.iter().position(|&b| b == b' ').unwrap_or(line.len());
    let version = line.get(..ver_end).unwrap_or_default();
    let minor = match version {
        b"HTTP/1.1" => 1,
        b"HTTP/1.0" => 0,
        _ => {
            return Err(if version_shape(version) {
                HttpError::Version
            } else {
                HttpError::Head
            });
        }
    };
    let mut rest = line.get(ver_end..).unwrap_or_default();
    if rest.is_empty() {
        return Err(HttpError::Head);
    }
    while let Some((&b' ', tail)) = rest.split_first() {
        rest = tail;
    }
    let Some((digits, tail)) = rest.split_at_checked(3) else {
        return Err(HttpError::Head);
    };
    if !digits.iter().all(u8::is_ascii_digit) {
        return Err(HttpError::Head);
    }
    if tail.first().is_some_and(|&b| b != b' ') || !tail.iter().copied().all(is_value_byte) {
        return Err(HttpError::Head);
    }
    let status = i64::from(digits.first().copied().unwrap_or(b'0').saturating_sub(b'0'))
        .saturating_mul(100)
        .saturating_add(
            i64::from(digits.get(1).copied().unwrap_or(b'0').saturating_sub(b'0'))
                .saturating_mul(10),
        )
        .saturating_add(i64::from(
            digits.get(2).copied().unwrap_or(b'0').saturating_sub(b'0'),
        ));
    Ok((minor, status))
}

fn parse_digits(s: &[u8]) -> Option<u64> {
    if s.is_empty() {
        return None;
    }
    let mut v: u64 = 0;
    for &b in s {
        if !b.is_ascii_digit() {
            return None;
        }
        let d = u64::from(b.saturating_sub(b'0'));
        v = v.saturating_mul(10).saturating_add(d);
    }
    Some(v)
}

fn parse_lengths(value: &[u8], seen: &mut bool, length: &mut u64) -> Result<(), HttpError> {
    for part in value.split(|&b| b == b',') {
        let Some(v) = parse_digits(trim_ows(part)) else {
            return Err(HttpError::Length);
        };
        if *seen && v != *length {
            return Err(HttpError::Length);
        }
        *seen = true;
        *length = v;
    }
    Ok(())
}

fn compute_framing(fields: &[HeaderField<'_>]) -> Result<(Frame, u64), HttpError> {
    let mut has_length = false;
    let mut chunked = false;
    let mut transfers = 0usize;
    let mut length = 0u64;
    for f in fields {
        if named(f.name, b"content-length") {
            parse_lengths(f.value, &mut has_length, &mut length)?;
        } else if named(f.name, b"transfer-encoding") {
            transfers = transfers.saturating_add(1);
            chunked = named(trim_ows(f.value), b"chunked");
        }
    }
    if has_length && transfers > 0 {
        return Err(HttpError::Ambiguous);
    }
    if transfers > 0 {
        if transfers != 1 || !chunked {
            return Err(HttpError::Transfer);
        }
        Ok((Frame::Chunked, 0))
    } else if has_length {
        Ok((Frame::Length, length))
    } else {
        Ok((Frame::Close, 0))
    }
}

#[allow(clippy::disallowed_methods, reason = "bounded by MAX_HEADERS")]
pub fn parse_response_head(buf: &[u8]) -> Result<HeadParse<'_>, TryReserveError> {
    let (start_line, mut at) = match next_line(buf, 0) {
        LineScan::Line { slice, next } => (slice, next),
        LineScan::Incomplete => return Ok(HeadParse::Incomplete),
        LineScan::Error(err) => return Ok(HeadParse::Error(err)),
    };
    let (minor, status) = match parse_response_line(start_line) {
        Ok(pair) => pair,
        Err(err) => return Ok(HeadParse::Error(err)),
    };
    let mut block = 0usize;
    let mut header_lines: Vec<&[u8]> = Vec::new();
    let end;
    loop {
        match next_line(buf, at) {
            LineScan::Line { slice, next } => {
                block = block.saturating_add(slice.len()).saturating_add(2);
                if block > MAX_BLOCK {
                    return Ok(HeadParse::Error(HttpError::BlockTooLarge));
                }
                if slice.is_empty() {
                    end = next;
                    break;
                }
                if header_lines.len() >= MAX_HEADERS {
                    return Ok(HeadParse::Error(HttpError::TooManyHeaders));
                }
                header_lines.try_reserve(1)?;
                header_lines.push(slice);
                at = next;
            }
            LineScan::Incomplete => {
                let pending = buf.len().saturating_sub(at);
                if block.saturating_add(pending) > MAX_BLOCK {
                    return Ok(HeadParse::Error(HttpError::BlockTooLarge));
                }
                return Ok(HeadParse::Incomplete);
            }
            LineScan::Error(err) => return Ok(HeadParse::Error(err)),
        }
    }

    let mut fields = Vec::new();
    fields.try_reserve_exact(header_lines.len())?;
    let mut folded = false;
    for (index, line) in header_lines.into_iter().enumerate() {
        if index != 0 && matches!(line.first(), Some(b' ' | b'\t')) {
            if !line.iter().copied().all(is_value_byte) {
                return Ok(HeadParse::Error(HttpError::Head));
            }
            folded = true;
            continue;
        }
        let Some(colon) = line.iter().position(|&b| b == b':') else {
            return Ok(HeadParse::Error(HttpError::Head));
        };
        let name = line.get(..colon).unwrap_or_default();
        let value = trim_ows(line.get(colon.saturating_add(1)..).unwrap_or_default());
        if !is_token(name) || !value.iter().copied().all(is_value_byte) {
            return Ok(HeadParse::Error(HttpError::Head));
        }
        fields.push(HeaderField { name, value });
    }
    if !(100..=599).contains(&status) {
        return Ok(HeadParse::Error(HttpError::Status));
    }
    if status == 101 {
        return Ok(HeadParse::Error(HttpError::Upgrade));
    }
    if folded {
        return Ok(HeadParse::Error(HttpError::ObsFold));
    }

    if status < 200 {
        return Ok(HeadParse::Ok {
            used: end,
            head: ResponseHead {
                minor,
                status,
                frame: Frame::Length,
                length: 0,
                fields,
            },
        });
    }

    let (frame, length) = match compute_framing(&fields) {
        Ok(f) => f,
        Err(err) => return Ok(HeadParse::Error(err)),
    };

    Ok(HeadParse::Ok {
        used: end,
        head: ResponseHead {
            minor,
            status,
            frame,
            length,
            fields,
        },
    })
}

fn has_connection_token(fields: &[HeaderField<'_>], token: &[u8]) -> bool {
    fields.iter().any(|f| {
        named(f.name, b"connection")
            && f.value
                .split(|&b| b == b',')
                .any(|part| named(trim_ows(part), token))
    })
}

/// Applies the `HttpWire.ResponseHead` framing rules. Returns `Ok(closes)` on
/// success.
pub fn apply_response_framing(
    head: &mut ResponseHead<'_>,
    head_only: bool,
    limit: u64,
) -> Result<bool, HttpError> {
    let mut closes = has_connection_token(&head.fields, b"close")
        || (head.minor == 0 && !has_connection_token(&head.fields, b"keep-alive"));
    let te10 = head.minor == 0 && head.frame == Frame::Chunked;
    if head.status >= 200 && (head_only || head.status == 204 || head.status == 304) {
        let announced =
            head.frame == Frame::Chunked || (head.frame == Frame::Length && head.length > 0);
        if announced && !head_only {
            closes = true;
        }
        head.frame = Frame::Length;
        head.length = 0;
    }
    if te10 && head.frame == Frame::Chunked {
        return Err(HttpError::Transfer);
    }
    if te10 || head.frame == Frame::Close {
        closes = true;
    }
    if head.frame == Frame::Length && head.length > limit {
        return Err(HttpError::TooLarge);
    }
    Ok(closes)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EncodeError {
    Argument(&'static str),
    Protocol { status: i64, message: &'static str },
    Heap,
}

fn host_text(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 253
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~' | b':'))
}

const MANAGED_HEADERS: &[&[u8]] = &[
    b"host",
    b"content-length",
    b"transfer-encoding",
    b"connection",
];

#[allow(clippy::too_many_arguments, clippy::disallowed_methods)]
pub fn encode_request<'a, I>(
    scheme: &str,
    host: &str,
    port: i64,
    method: &str,
    target: &str,
    headers: I,
    body_len: usize,
    max_body_bytes: i64,
    work: &mut usize,
) -> Result<String, EncodeError>
where
    I: Iterator<Item = (&'a str, &'a str)> + Clone,
{
    if scheme != "http" && scheme != "https" {
        return Err(EncodeError::Argument(
            "http: the scheme must be http or https",
        ));
    }
    *work = work.saturating_add(host.len().min(253));
    if !host_text(host) {
        return Err(EncodeError::Argument("http: invalid host"));
    }
    let Ok(port_u16) = u16::try_from(port).map(|p| if p == 0 { None } else { Some(p) }) else {
        return Err(EncodeError::Argument("http: port must be 1..65535"));
    };
    let Some(port_u16) = port_u16 else {
        return Err(EncodeError::Argument("http: port must be 1..65535"));
    };
    let max_body = usize::try_from(max_body_bytes).unwrap_or(usize::MAX);
    if body_len > max_body {
        return Err(EncodeError::Protocol {
            status: 413,
            message: "http: request body exceeds max_body_bytes",
        });
    }
    *work = work.saturating_add(method.len());
    if !is_token(method.as_bytes()) || method == "CONNECT" {
        return Err(EncodeError::Protocol {
            status: 400,
            message: "http: invalid method",
        });
    }
    *work = work.saturating_add(target.len());
    if target.is_empty() || target.bytes().any(|b| !(33..=126).contains(&b)) {
        return Err(EncodeError::Protocol {
            status: 400,
            message: "http: invalid request target",
        });
    }

    let literal = host.contains(':');
    let default_port = if scheme == "https" { 443 } else { 80 };
    let has_port = port_u16 != default_port;
    let has_length = body_len > 0 || matches!(method, "POST" | "PUT" | "PATCH");
    let mut count = 1usize.saturating_add(usize::from(has_length));
    let mut block = host.len().saturating_add(10);
    if literal {
        block = block.saturating_add(2);
    }
    if has_port {
        block = block
            .saturating_add(2)
            .saturating_add(usize::try_from(port_u16.ilog10()).unwrap_or_default());
    }
    if has_length {
        block = block.saturating_add(19).saturating_add(
            usize::try_from(body_len.checked_ilog10().unwrap_or_default()).unwrap_or_default(),
        );
    }
    let mut extra = 0usize;
    for (name, value) in headers.clone() {
        count = count.saturating_add(1);
        *work = work.saturating_add(64);
        if count > MAX_HEADERS {
            return Err(EncodeError::Protocol {
                status: 431,
                message: "http: too many headers",
            });
        }
        let mut line = name.len().saturating_add(2);
        let too_long = EncodeError::Protocol {
            status: 431,
            message: "http: a header line is too large",
        };
        if line > MAX_LINE {
            return Err(too_long);
        }
        *work = work.saturating_add(name.len());
        if !is_token(name.as_bytes()) {
            return Err(EncodeError::Protocol {
                status: 400,
                message: "http: header names must be HTTP tokens",
            });
        }
        if MANAGED_HEADERS.iter().any(|&m| named(name.as_bytes(), m)) {
            return Err(EncodeError::Protocol {
                status: 400,
                message: "http: Host, Content-Length, Transfer-Encoding and Connection are set by the client",
            });
        }
        for ch in value.chars() {
            *work = work.saturating_add(ch.len_utf8());
            line = line.saturating_add(1);
            if line > MAX_LINE {
                return Err(too_long);
            }
            if !u8::try_from(u32::from(ch)).is_ok_and(is_value_byte) {
                return Err(EncodeError::Protocol {
                    status: 400,
                    message: "http: header values must be Latin-1 text without control characters",
                });
            }
            extra = extra.saturating_add(ch.len_utf8().saturating_sub(1));
        }
        block = block.saturating_add(line).saturating_add(2);
        if block > MAX_BLOCK {
            return Err(EncodeError::Protocol {
                status: 431,
                message: "http: headers are too large",
            });
        }
    }

    let mut out = String::new();
    let capacity = method
        .len()
        .saturating_add(target.len())
        .saturating_add(12)
        .saturating_add(block)
        .saturating_add(extra);
    out.try_reserve_exact(capacity)
        .map_err(|_| EncodeError::Heap)?;
    let _ = write!(out, "{method} {target} HTTP/1.1\r\nHost: ");
    if literal {
        let _ = write!(out, "[{host}]");
    } else {
        out.push_str(host);
    }
    if has_port {
        let _ = write!(out, ":{port_u16}");
    }
    out.push_str("\r\n");
    if has_length {
        let _ = write!(out, "Content-Length: {body_len}\r\n");
    }
    for (name, value) in headers {
        let _ = write!(out, "{name}: {value}\r\n");
    }
    out.push_str("\r\n");
    Ok(out)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i64)]
pub enum BodyState {
    Size = 1,
    Extension = 2,
    SizeLf = 3,
    Chunk = 4,
    ChunkCr = 5,
    ChunkLf = 6,
    Trailer = 7,
    TrailerName = 8,
    TrailerValue = 9,
    TrailerLf = 10,
    EndLf = 11,
    Done = 12,
}

impl BodyState {
    pub fn from_i64(v: i64) -> Option<Self> {
        Some(match v {
            1 => Self::Size,
            2 => Self::Extension,
            3 => Self::SizeLf,
            4 => Self::Chunk,
            5 => Self::ChunkCr,
            6 => Self::ChunkLf,
            7 => Self::Trailer,
            8 => Self::TrailerName,
            9 => Self::TrailerValue,
            10 => Self::TrailerLf,
            11 => Self::EndLf,
            12 => Self::Done,
            _ => return None,
        })
    }
}

const FORBIDDEN_TRAILERS: &[&[u8]] = &[
    b"content-length",
    b"transfer-encoding",
    b"host",
    b"connection",
    b"trailer",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChunkDecoder {
    pub state: BodyState,
    pub remaining: u64,
    pub size: u64,
    pub line: usize,
    pub block: usize,
    pub count: usize,
    pub name: [u8; MAX_TRAILER_NAME],
    pub name_kept: usize,
    pub name_len: usize,
    pub total: u64,
    pub limit: u64,
}

pub struct ChunkStep {
    pub done: bool,
    pub next: usize,
    pub runs: Vec<usize>,
}

impl ChunkDecoder {
    pub fn new(limit: u64) -> Self {
        Self {
            state: BodyState::Size,
            remaining: 0,
            size: 0,
            line: 0,
            block: 0,
            count: 0,
            name: [0; MAX_TRAILER_NAME],
            name_kept: 0,
            name_len: 0,
            total: 0,
            limit,
        }
    }

    pub fn skip(&mut self, bytes: u64) -> bool {
        if self.state != BodyState::Chunk || bytes < 1 || bytes > self.remaining {
            return false;
        }
        self.total = self.total.saturating_add(bytes);
        self.remaining = self.remaining.saturating_sub(bytes);
        if self.remaining == 0 {
            self.state = BodyState::ChunkCr;
        }
        true
    }

    fn size_done(&mut self) -> Result<(), HttpError> {
        if self.total > self.limit || self.size > self.limit.saturating_sub(self.total) {
            return Err(HttpError::TooLarge);
        }
        self.line = 0;
        if self.size == 0 {
            self.state = BodyState::Trailer;
        } else {
            self.remaining = self.size;
            self.size = 0;
            self.state = BodyState::Chunk;
        }
        Ok(())
    }

    fn size_byte(&mut self, c: u8) -> Result<(), HttpError> {
        if self.line > 0 && c == b'\r' {
            self.state = BodyState::SizeLf;
            return Ok(());
        }
        let hex = match c {
            b'0'..=b'9' => Some(u64::from(c.saturating_sub(b'0'))),
            b'a'..=b'f' => Some(u64::from(c.saturating_sub(b'a')).saturating_add(10)),
            b'A'..=b'F' => Some(u64::from(c.saturating_sub(b'A')).saturating_add(10)),
            _ => None,
        };
        if self.state == BodyState::Size
            && let Some(d) = hex
        {
            self.size = self.size.saturating_mul(16).saturating_add(d);
        } else if self.state == BodyState::Size && self.line > 0 && c == b';' {
            self.state = BodyState::Extension;
        } else if self.state != BodyState::Extension || !(32..=126).contains(&c) {
            return Err(HttpError::Chunk);
        }
        self.line = self.line.saturating_add(1);
        if self.line > MAX_LINE {
            return Err(HttpError::LineTooLong);
        }
        Ok(())
    }

    fn trailer_name(&mut self, c: u8) -> bool {
        if c == b':' && self.name_len > 0 {
            let kept = self.name.get(..self.name_kept).unwrap_or_default();
            if self.name_len == self.name_kept && FORBIDDEN_TRAILERS.contains(&kept) {
                return false;
            }
            self.state = BodyState::TrailerValue;
            return true;
        }
        if !is_token_byte(c) {
            return false;
        }
        if let Some(slot) = self.name.get_mut(self.name_kept) {
            *slot = c.to_ascii_lowercase();
            self.name_kept = self.name_kept.saturating_add(1);
        }
        self.name_len = self.name_len.saturating_add(1);
        true
    }

    fn trailer_byte(&mut self, c: u8) -> Result<(), HttpError> {
        if self.state == BodyState::Trailer && c != b'\r' {
            self.name_kept = 0;
            self.name_len = 0;
            self.state = BodyState::TrailerName;
        }
        let good = match self.state {
            BodyState::Trailer => {
                self.state = BodyState::EndLf;
                return Ok(());
            }
            BodyState::TrailerName => self.trailer_name(c),
            BodyState::TrailerValue => {
                if c == b'\r' {
                    self.state = BodyState::TrailerLf;
                    return Ok(());
                }
                is_value_byte(c)
            }
            BodyState::TrailerLf => {
                if c != b'\n' {
                    return Err(HttpError::Trailer);
                }
                self.block = self.block.saturating_add(self.line).saturating_add(2);
                if self.block > MAX_BLOCK {
                    return Err(HttpError::BlockTooLarge);
                }
                self.line = 0;
                self.state = BodyState::Trailer;
                self.count = self.count.saturating_add(1);
                if self.count > MAX_HEADERS {
                    return Err(HttpError::TooManyHeaders);
                }
                return Ok(());
            }
            BodyState::EndLf => {
                if c != b'\n' {
                    return Err(HttpError::Trailer);
                }
                self.block = self.block.saturating_add(2);
                if self.block > MAX_BLOCK {
                    return Err(HttpError::BlockTooLarge);
                }
                self.state = BodyState::Done;
                return Ok(());
            }
            _ => false,
        };
        if !good {
            return Err(HttpError::Trailer);
        }
        self.line = self.line.saturating_add(1);
        if self.line > MAX_LINE {
            return Err(HttpError::LineTooLong);
        }
        Ok(())
    }

    fn frame_byte(&mut self, c: u8) -> Result<(), HttpError> {
        match self.state {
            BodyState::Size | BodyState::Extension => self.size_byte(c),
            BodyState::SizeLf => {
                if c != b'\n' {
                    Err(HttpError::Chunk)
                } else {
                    self.size_done()
                }
            }
            BodyState::ChunkCr => {
                if c != b'\r' {
                    Err(HttpError::ChunkEnd)
                } else {
                    self.state = BodyState::ChunkLf;
                    Ok(())
                }
            }
            BodyState::ChunkLf => {
                if c != b'\n' {
                    Err(HttpError::ChunkEnd)
                } else {
                    self.state = BodyState::Size;
                    Ok(())
                }
            }
            _ => self.trailer_byte(c),
        }
    }

    /// Decodes `buf[from..]` into a [`ChunkStep`] where `runs` is
    /// `[start, len, ...]`.
    #[allow(clippy::disallowed_methods, reason = "reserve bounded by buf.len()")]
    pub fn decode(
        &mut self,
        buf: &[u8],
        from: usize,
    ) -> Result<Result<ChunkStep, HttpError>, TryReserveError> {
        let slice = buf.get(from..).unwrap_or_default();
        let mut at = 0usize;
        let mut runs = Vec::new();
        while at < slice.len() && self.state != BodyState::Done {
            if self.state == BodyState::Chunk {
                let avail = slice.len().saturating_sub(at);
                let take = usize::try_from(self.remaining).map_or(avail, |rem| rem.min(avail));
                if take > 0 {
                    runs.try_reserve(2)?;
                    runs.push(from.saturating_add(at));
                    runs.push(take);
                    self.total = self
                        .total
                        .saturating_add(u64::try_from(take).unwrap_or(u64::MAX));
                    self.remaining = self
                        .remaining
                        .saturating_sub(u64::try_from(take).unwrap_or(u64::MAX));
                    at = at.saturating_add(take);
                }
                if self.remaining == 0 {
                    self.state = BodyState::ChunkCr;
                }
            } else if let Some(&b) = slice.get(at) {
                if let Err(err) = self.frame_byte(b) {
                    return Ok(Err(err));
                }
                at = at.saturating_add(1);
            } else {
                break;
            }
        }
        Ok(Ok(ChunkStep {
            done: self.state == BodyState::Done,
            next: from.saturating_add(at),
            runs,
        }))
    }
}

#[cfg(test)]
#[allow(clippy::type_complexity)]
mod tests {
    #[allow(clippy::too_many_arguments)]
    fn encode_request<'a>(
        scheme: &str,
        host: &str,
        port: i64,
        method: &str,
        target: &str,
        headers: impl Iterator<Item = (&'a str, &'a str)> + Clone,
        body: usize,
        limit: i64,
    ) -> Result<String, EncodeError> {
        super::encode_request(
            scheme, host, port, method, target, headers, body, limit, &mut 0,
        )
    }

    use super::*;

    #[test]
    fn encode_request_table() {
        let valid_cases: &[(
            &str,
            &str,
            i64,
            &str,
            &str,
            &[(&str, &str)],
            usize,
            i64,
            &str,
        )] = &[
            (
                "http",
                "example.com",
                80,
                "GET",
                "/",
                &[],
                0,
                1024,
                "GET / HTTP/1.1\r\nHost: example.com\r\n\r\n",
            ),
            (
                "https",
                "example.com",
                443,
                "GET",
                "/x?a=1",
                &[("X-Test", "v")],
                0,
                1024,
                "GET /x?a=1 HTTP/1.1\r\nHost: example.com\r\nX-Test: v\r\n\r\n",
            ),
            (
                "http",
                "::1",
                8080,
                "POST",
                "/p",
                &[],
                2,
                1024,
                "POST /p HTTP/1.1\r\nHost: [::1]:8080\r\nContent-Length: 2\r\n\r\n",
            ),
            (
                "http",
                "h",
                80,
                "PUT",
                "/",
                &[],
                0,
                1024,
                "PUT / HTTP/1.1\r\nHost: h\r\nContent-Length: 0\r\n\r\n",
            ),
        ];
        for &(scheme, host, port, method, target, hdrs, body_len, max_body, expected) in valid_cases
        {
            let got = encode_request(
                scheme,
                host,
                port,
                method,
                target,
                hdrs.iter().copied(),
                body_len,
                max_body,
            );
            assert_eq!(got.as_deref(), Ok(expected), "{method} {target}");
        }

        let error_cases: &[(
            &str,
            &str,
            i64,
            &str,
            &str,
            &[(&str, &str)],
            usize,
            i64,
            Option<i64>,
        )] = &[
            ("ftp", "h", 80, "GET", "/", &[], 0, 1024, None),
            ("http", "bad host", 80, "GET", "/", &[], 0, 1024, None),
            ("http", "h", 0, "GET", "/", &[], 0, 1024, None),
            ("http", "h", 80, "POST", "/", &[], 3, 2, Some(413)),
            ("http", "h", 80, "CONNECT", "/", &[], 0, 1024, Some(400)),
            ("http", "h", 80, "GET", "/a b", &[], 0, 1024, Some(400)),
            ("http", "h", 80, "GET", "/\r\n", &[], 0, 1024, Some(400)),
            (
                "http",
                "h",
                80,
                "GET",
                "/",
                &[("Host", "x")],
                0,
                1024,
                Some(400),
            ),
            (
                "http",
                "h",
                80,
                "GET",
                "/",
                &[("a b", "x")],
                0,
                1024,
                Some(400),
            ),
            (
                "http",
                "h",
                80,
                "GET",
                "/",
                &[("X-A", "a\nb")],
                0,
                1024,
                Some(400),
            ),
            (
                "http",
                "h",
                80,
                "GET",
                "/",
                &[("X-A", "\u{0100}")],
                0,
                1024,
                Some(400),
            ),
        ];
        for &(scheme, host, port, method, target, hdrs, body_len, max_body, expected_status) in
            error_cases
        {
            let got = encode_request(
                scheme,
                host,
                port,
                method,
                target,
                hdrs.iter().copied(),
                body_len,
                max_body,
            );
            match (got, expected_status) {
                (Err(EncodeError::Argument(_)), None) => {}
                (Err(EncodeError::Protocol { status, .. }), Some(exp)) => {
                    assert_eq!(status, exp, "{method} {target}");
                }
                other => panic!("unexpected result for {method} {target}: {other:?}"),
            }
        }

        // Line, count, and block limits (431).
        let big_val = "a".repeat(MAX_LINE);
        assert!(matches!(
            encode_request(
                "http",
                "h",
                80,
                "GET",
                "/",
                [("X-A", big_val.as_str())].into_iter(),
                0,
                1024
            ),
            Err(EncodeError::Protocol { status: 431, .. })
        ));
        let many = core::iter::repeat_n(("X-A", "1"), MAX_HEADERS);
        assert!(matches!(
            encode_request("http", "h", 80, "GET", "/", many, 0, 1024),
            Err(EncodeError::Protocol { status: 431, .. })
        ));
    }

    #[test]
    fn parse_response_and_framing_table() {
        let ok_cases: &[(&[u8], bool, i64, Frame, u64, bool)] = &[
            (
                b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n",
                false,
                200,
                Frame::Length,
                2,
                false,
            ),
            (
                b"HTTP/1.1 200 Ol\xe9\r\nContent-Length: 5, 5\r\n\r\n",
                false,
                200,
                Frame::Length,
                5,
                false,
            ),
            (
                b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 2\r\n\r\n",
                false,
                200,
                Frame::Length,
                2,
                true,
            ),
            (
                b"HTTP/1.0 200 OK\r\nContent-Length: 2\r\n\r\n",
                false,
                200,
                Frame::Length,
                2,
                true,
            ),
            (
                b"HTTP/1.0 200 OK\r\n\r\n",
                false,
                200,
                Frame::Close,
                0,
                true,
            ),
            (
                b"HTTP/1.0 200 OK\r\nConnection: Foo, Keep-Alive\r\nContent-Length: 2\r\n\r\n",
                false,
                200,
                Frame::Length,
                2,
                false,
            ),
            (
                b"HTTP/1.0 200 OK\r\nConnection: keep-alive\r\n\r\n",
                false,
                200,
                Frame::Close,
                0,
                true,
            ),
            (
                b"HTTP/1.0 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: keep-alive\r\n\r\n",
                true,
                200,
                Frame::Length,
                0,
                true,
            ),
            (
                b"HTTP/1.0 204 No Content\r\nTransfer-Encoding: chunked\r\n\r\n",
                false,
                204,
                Frame::Length,
                0,
                true,
            ),
            (
                b"HTTP/1.1 304 Not Modified\r\nTransfer-Encoding: chunked\r\n\r\n",
                false,
                304,
                Frame::Length,
                0,
                true,
            ),
            (
                b"HTTP/1.1 100 Continue\r\n\r\n",
                false,
                100,
                Frame::Length,
                0,
                false,
            ),
        ];
        for &(raw, head_only, exp_status, exp_frame, exp_len, exp_closes) in ok_cases {
            let HeadParse::Ok { mut head, .. } = parse_response_head(raw).unwrap() else {
                panic!("expected Ok for {:?}", core::str::from_utf8(raw));
            };
            let closes = apply_response_framing(&mut head, head_only, 1024).unwrap();
            assert_eq!(head.status, exp_status);
            assert_eq!(head.frame, exp_frame);
            assert_eq!(head.length, exp_len);
            assert_eq!(closes, exp_closes, "{:?}", core::str::from_utf8(raw));
        }

        let err_cases: &[(&[u8], bool, HttpError)] = &[
            (b"HTTP/1.1 200 OK\0\r\n\r\n", false, HttpError::Head),
            (b"HTTP/1.1 200 O\rK\r\n\r\n", false, HttpError::Head),
            (b"HTTP/1.1 200 OK\n\n", false, HttpError::BareLf),
            (b"HTTP/2.0 200 OK\r\n\r\n", false, HttpError::Version),
            (b"HTTP/1.1 101 Switching\r\n\r\n", false, HttpError::Upgrade),
            (b"HTTP/1.1 099 Bad\r\n\r\n", false, HttpError::Status),
            (
                b"HTTP/1.1 200 OK\r\nX-A: 1\r\n folded\r\n\r\n",
                false,
                HttpError::ObsFold,
            ),
            (
                b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nContent-Length: 6\r\n\r\n",
                false,
                HttpError::Length,
            ),
            (
                b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nTransfer-Encoding: chunked\r\n\r\n",
                false,
                HttpError::Ambiguous,
            ),
            (
                b"HTTP/1.1 200 OK\r\nTransfer-Encoding: gzip\r\n\r\n",
                false,
                HttpError::Transfer,
            ),
            (
                b"HTTP/1.0 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n",
                false,
                HttpError::Transfer,
            ),
            (
                b"HTTP/1.1 200 OK\r\nContent-Length: 2048\r\n\r\n",
                false,
                HttpError::TooLarge,
            ),
        ];
        for &(raw, head_only, exp_err) in err_cases {
            let parsed = parse_response_head(raw).unwrap();
            let got_err = match parsed {
                HeadParse::Error(e) => e,
                HeadParse::Ok { mut head, .. } => {
                    apply_response_framing(&mut head, head_only, 1024).unwrap_err()
                }
                HeadParse::Incomplete => panic!("unexpected incomplete"),
            };
            assert_eq!(got_err, exp_err, "{:?}", core::str::from_utf8(raw));
        }
    }

    #[test]
    #[allow(clippy::disallowed_methods)]
    fn malformed_header_messages_match_c() {
        for line in [b"X : y".as_slice(), b" folded", b"X: y\0"] {
            let mut raw = b"HTTP/1.1 200 OK\r\n".to_vec();
            raw.extend_from_slice(line);
            raw.extend_from_slice(b"\r\n\r\n");
            let HeadParse::Error(error) = parse_response_head(&raw).unwrap() else {
                panic!("malformed header passed");
            };
            assert_eq!(error.text(), "invalid HTTP head");
        }
    }

    #[test]
    #[allow(clippy::disallowed_methods)]
    fn response_scan_needs_one_byte_past_an_unterminated_full_block() {
        let mut bytes = b"HTTP/1.1 200 OK\r\n".to_vec();
        for _ in 0..8 {
            bytes.extend_from_slice(b"X: ");
            bytes.extend(core::iter::repeat_n(b'a', 8187));
            bytes.extend_from_slice(b"\r\n");
        }
        for (next, error) in [
            (b'\r', HttpError::BlockTooLarge),
            (b'\n', HttpError::BareLf),
        ] {
            let mut scan = ResponseScan::default();
            assert_eq!(scan.advance(&bytes), Ok(false));
            assert_eq!(scan.allowance(), 1);
            bytes.push(next);
            assert_eq!(scan.advance(&bytes), Err(error));
            bytes.pop();
        }
    }

    #[test]
    fn oversized_request_stops_visiting_headers() {
        let visited = core::cell::Cell::new(0);
        let headers = core::iter::repeat_n(("X", "v"), 98)
            .chain(core::iter::repeat(("!", "\0")))
            .inspect(|_| visited.set(visited.get() + 1));
        let result = encode_request("http", "h", 80, "POST", "/", headers, 0, 1024);
        assert!(matches!(
            result,
            Err(EncodeError::Protocol { status: 431, .. })
        ));
        assert_eq!(visited.get(), 99);
    }

    #[test]
    #[allow(clippy::disallowed_methods)]
    fn response_scan_is_linear_across_single_byte_reads() {
        let mut bytes = b"HTTP/1.1 200 OK\r\n".to_vec();
        for _ in 0..15 {
            bytes.extend_from_slice(b"X: ");
            bytes.extend(core::iter::repeat_n(b'a', 4091));
            bytes.extend_from_slice(b"\r\n");
        }
        bytes.extend_from_slice(b"\r\n");
        let mut scan = ResponseScan::default();
        for end in 1..bytes.len() {
            assert_eq!(scan.advance(&bytes[..end]), Ok(false));
            assert_eq!(scan.scanned(), end);
        }
        assert_eq!(scan.advance(&bytes), Ok(true));
        assert_eq!(scan.scanned(), bytes.len());
    }

    #[test]
    fn chunk_decoder_table() {
        let mut dec = ChunkDecoder::new(1024);
        let step = dec
            .decode(
                b"3;ext=1\r\nab\xC3\r\n2\r\n\xB1z\r\n0\r\nX-Tr: 1\r\n\r\n",
                0,
            )
            .unwrap()
            .unwrap();
        assert!(step.done);
        assert_eq!(step.runs.as_slice(), &[9, 3, 17, 2]);

        let bad_cases: &[(&[u8], u64, HttpError)] = &[
            (b"ZZ\r\n", 1024, HttpError::Chunk),
            (b"1\r\naXX", 1024, HttpError::ChunkEnd),
            (b"3\r\nabc\r\n0\r\n\r\n", 2, HttpError::TooLarge),
            (b"0\r\nContent-Length: 0\r\n\r\n", 1024, HttpError::Trailer),
        ];
        for &(input, limit, exp) in bad_cases {
            let mut d = ChunkDecoder::new(limit);
            assert_eq!(d.decode(input, 0).unwrap().err(), Some(exp));
        }
    }
}
