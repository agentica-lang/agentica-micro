use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

use micro_builtins::http::{
    BodyState, CHUNK_FIELDS, ChunkDecoder, ChunkStep, EncodeError, Frame, HEADER_FIELDS, HeadParse,
    Http, HttpError, MAX_BLOCK, MAX_HEAD, MAX_HEADERS, MAX_LINE, RESPONSE_HEAD_FIELDS,
    apply_response_framing, encode_request, latin1_to_string, lower_name_to_string,
    parse_response_head,
};
use micro_diag::Code;
use micro_ports::Host;
use micro_value::{List, StructType, Value};

use super::net::{
    Call, End, NetWait, READ_FAILED, SOCKET, SOCKET_CLOSED, Side, Step, TLS_CONTEXT, copy_net_error,
};
use super::object::Sink;
use super::{At, Fault, Flow, INTERNAL, Turn, Vm, WRONG_TAG};

const HEAP: Code = Code::RuntimeHeapLimit;

impl Vm<'_> {
    fn find_struct(&self, name: &str, fields: &[&str]) -> Result<&Rc<StructType>, Fault> {
        let index = self
            .program
            .structs
            .iter()
            .position(|s| {
                s.name == name
                    && s.fields.len() == fields.len()
                    && s.fields.iter().copied().eq(fields.iter().copied())
            })
            .ok_or(INTERNAL)?;
        self.structs.get(index).ok_or(INTERNAL).map_err(Into::into)
    }

    fn http_error_result(&self, status: i64, message: &str) -> Result<Value, Fault> {
        let text = Value::try_string(message).map_err(|_| HEAP)?;
        let Some(kit) = &self.error_kit else {
            return Value::try_result(false, text).map_err(|_| HEAP.into());
        };
        let (kind, code) = if status == 413 || status == 431 {
            (
                "http.too_large",
                Some(self.optional(Some(Value::int(status)))?),
            )
        } else {
            ("http.protocol", None)
        };
        Ok(kit.system_failure(kind, text, code, None, &self.call_place()?)?)
    }

    fn http_error(&self, err: HttpError) -> Result<Value, Fault> {
        let mut msg = Sink {
            text: String::new(),
            full: false,
        };
        write!(msg, "http: {}", err.text()).map_err(|_| HEAP)?;
        self.http_error_result(err.code(), &msg.text)
    }

    pub(super) fn http_builtin<H: Host>(
        &mut self,
        host: &H,
        op: Http,
        start: usize,
        arity: usize,
        turn: &mut Turn,
    ) -> Result<Flow, Fault> {
        match op {
            Http::EncodeRequest => {
                let value = self.http_encode_request(start, turn)?;
                *self.register_mut(0, start)? = value;
                Ok(Flow::Next)
            }
            Http::Chunked => {
                let value = self.http_chunked(start)?;
                *self.register_mut(0, start)? = value;
                Ok(Flow::Next)
            }
            Http::Chunk => {
                let value = self.http_chunk(start, turn)?;
                *self.register_mut(0, start)? = value;
                Ok(Flow::Next)
            }
            Http::ChunkRead => {
                let value = self.http_chunk_read(start)?;
                *self.register_mut(0, start)? = value;
                Ok(Flow::Next)
            }
            Http::ReadResponse
            | Http::Idle
            | Http::CleanEof
            | Http::CloseWrite
            | Http::ConnectContext => {
                let mut units = 0;
                let flow =
                    self.net_builtin(host, start, arity, turn, false, false, |vm, call, wait| {
                        vm.http_net_step(op, call, wait, &mut units)
                    });
                turn.charge(units);
                flow
            }
        }
    }

    fn arg(&self, start: usize, offset: usize) -> Result<&Value, Fault> {
        self.register(0, start.saturating_add(offset))
    }

    #[allow(clippy::disallowed_methods, reason = "exact capacity reserved")]
    fn http_encode_request(&self, start: usize, turn: &mut Turn) -> Result<Value, Fault> {
        let scheme = self.arg(start, 0)?.as_str().ok_or(WRONG_TAG)?;
        let host = self.arg(start, 1)?.as_str().ok_or(WRONG_TAG)?;
        let port = self.arg(start, 2)?.as_int().ok_or(WRONG_TAG)?;
        let method = self.arg(start, 3)?.as_str().ok_or(WRONG_TAG)?;
        let target = self.arg(start, 4)?.as_str().ok_or(WRONG_TAG)?;
        let headers_list = self.arg(start, 5)?.as_list().ok_or(WRONG_TAG)?;
        let body = self.arg(start, 6)?.as_bytes().ok_or(WRONG_TAG)?;
        let max_body = self.arg(start, 7)?.as_int().ok_or(WRONG_TAG)?;
        if max_body < 1 {
            return Err(INTERNAL.into());
        }

        let bad = core::cell::Cell::new(None);
        let headers = headers_list.iter().map(|item| {
            let pair = (|| -> Result<_, Fault> {
                let (_, fields) = item.as_struct().ok_or(WRONG_TAG)?;
                let [name, value] = fields else {
                    return Err(INTERNAL.into());
                };
                Ok((
                    name.as_str().ok_or(WRONG_TAG)?,
                    value.as_str().ok_or(WRONG_TAG)?,
                ))
            })();
            pair.unwrap_or_else(|code| {
                bad.set(Some(code));
                ("", "")
            })
        });
        let mut work = 0;
        let result = encode_request(
            scheme,
            host,
            port,
            method,
            target,
            headers,
            body.len(),
            max_body,
            &mut work,
        );
        turn.charge(work / 64);
        if let Some(fault) = bad.take() {
            return Err(fault);
        }
        match result {
            Ok(encoded) => {
                turn.charge(encoded.len() / 64);
                let text = Value::try_owned_string(encoded).map_err(|_| HEAP)?;
                Value::try_result(true, text).map_err(|_| HEAP.into())
            }
            Err(EncodeError::Heap) => Err(HEAP.into()),
            Err(EncodeError::Argument(msg)) => {
                let text = Value::try_string(msg).map_err(|_| HEAP)?;
                let Some(kit) = &self.error_kit else {
                    return Value::try_result(false, text).map_err(|_| HEAP.into());
                };
                Ok(kit.system_failure("argument", text, None, None, &self.call_place()?)?)
            }
            Err(EncodeError::Protocol { status, message }) => {
                self.http_error_result(status, message)
            }
        }
    }

    fn store_chunk_state(
        &self,
        chunk_ty: &Rc<StructType>,
        done: bool,
        next: usize,
        runs: Value,
        dec: &ChunkDecoder,
    ) -> Result<Value, Fault> {
        let name_bytes = dec.name.get(..dec.name_kept).unwrap_or_default();
        let name_str = core::str::from_utf8(name_bytes).map_err(|_| INTERNAL)?;
        let fields = [
            Value::bool(done),
            Value::int(i64::try_from(next).map_err(|_| INTERNAL)?),
            runs,
            Value::int(dec.state as i64),
            Value::int(i64::try_from(dec.remaining).unwrap_or(i64::MAX)),
            Value::int(i64::try_from(dec.size).unwrap_or(-1)),
            Value::int(i64::try_from(dec.line).map_err(|_| INTERNAL)?),
            Value::int(i64::try_from(dec.block).map_err(|_| INTERNAL)?),
            Value::int(i64::try_from(dec.count).map_err(|_| INTERNAL)?),
            Value::try_string(name_str).map_err(|_| HEAP)?,
            Value::int(i64::try_from(dec.name_len).map_err(|_| INTERNAL)?),
            Value::int(i64::try_from(dec.total).unwrap_or(i64::MAX)),
            Value::int(i64::try_from(dec.limit).unwrap_or(i64::MAX)),
        ];
        Value::try_struct(chunk_ty, fields.into_iter()).map_err(|_| HEAP.into())
    }

    fn load_chunk_state(
        &self,
        chunk_ty: &Rc<StructType>,
        value: &Value,
    ) -> Result<ChunkDecoder, Fault> {
        let (ty, fields) = value.as_struct().ok_or(WRONG_TAG)?;
        if !core::ptr::eq(ty, chunk_ty.as_ref()) || fields.len() != 13 {
            return Err(INTERNAL.into());
        }
        let int_in = |idx: usize, low: i64, high: i64| -> Result<i64, Fault> {
            let v = fields.get(idx).and_then(Value::as_int).ok_or(INTERNAL)?;
            if v < low || v > high {
                return Err(INTERNAL.into());
            }
            Ok(v)
        };
        let limit = u64::try_from(int_in(12, 1, i64::MAX)?).map_err(|_| INTERNAL)?;
        let state_raw = int_in(3, BodyState::Size as i64, BodyState::Done as i64)?;
        let state = BodyState::from_i64(state_raw).ok_or(INTERNAL)?;
        let remaining = u64::try_from(int_in(4, 0, i64::MAX)?).map_err(|_| INTERNAL)?;
        // -1 records a size above the largest supported body limit.
        let size = u64::try_from(int_in(5, -1, i64::MAX)?).unwrap_or(u64::MAX);
        let line = usize::try_from(int_in(6, 0, i64::try_from(MAX_LINE).unwrap_or(i64::MAX))?)
            .map_err(|_| INTERNAL)?;
        let block = usize::try_from(int_in(7, 0, i64::try_from(MAX_BLOCK).unwrap_or(i64::MAX))?)
            .map_err(|_| INTERNAL)?;
        let count = usize::try_from(int_in(
            8,
            0,
            i64::try_from(MAX_HEADERS).unwrap_or(i64::MAX),
        )?)
        .map_err(|_| INTERNAL)?;
        let total = u64::try_from(int_in(11, 0, i64::try_from(limit).unwrap_or(i64::MAX))?)
            .map_err(|_| INTERNAL)?;
        let name_str = fields.get(9).and_then(Value::as_str).ok_or(INTERNAL)?;
        let name_bytes = name_str.as_bytes();
        let name_len = usize::try_from(int_in(
            10,
            i64::try_from(name_bytes.len()).map_err(|_| INTERNAL)?,
            i64::try_from(MAX_LINE).unwrap_or(i64::MAX),
        )?)
        .map_err(|_| INTERNAL)?;

        let mut dec = ChunkDecoder::new(limit);
        if name_bytes.len() > dec.name.len()
            || (name_len > name_bytes.len() && name_bytes.len() < dec.name.len())
        {
            return Err(INTERNAL.into());
        }
        if let Some(dst) = dec.name.get_mut(..name_bytes.len()) {
            dst.copy_from_slice(name_bytes);
        }
        dec.name_kept = name_bytes.len();
        dec.name_len = name_len;
        dec.state = state;
        dec.remaining = remaining;
        dec.size = size;
        dec.line = line;
        dec.block = block;
        dec.count = count;
        dec.total = total;
        Ok(dec)
    }

    fn http_chunked(&self, start: usize) -> Result<Value, Fault> {
        let limit = self.arg(start, 0)?.as_int().ok_or(WRONG_TAG)?;
        let Ok(limit_u64) = u64::try_from(limit).map(|l| if l < 1 { None } else { Some(l) }) else {
            return Err(INTERNAL.into());
        };
        let Some(limit_u64) = limit_u64 else {
            return Err(INTERNAL.into());
        };
        let chunk_ty = self.find_struct("HttpWire.Chunk", CHUNK_FIELDS)?;
        let dec = ChunkDecoder::new(limit_u64);
        let empty = Value::try_list(List::new()).map_err(|_| HEAP)?;
        self.store_chunk_state(chunk_ty, false, 0, empty, &dec)
    }

    #[allow(clippy::disallowed_methods, reason = "exact capacity reserved")]
    fn http_chunk(&self, start: usize, turn: &mut Turn) -> Result<Value, Fault> {
        let chunk_ty = self.find_struct("HttpWire.Chunk", CHUNK_FIELDS)?;
        let mut dec = self.load_chunk_state(chunk_ty, self.arg(start, 0)?)?;
        let data = self.arg(start, 1)?.as_bytes().ok_or(WRONG_TAG)?;
        let from_raw = self.arg(start, 2)?.as_int().ok_or(WRONG_TAG)?;
        let Ok(from) = usize::try_from(from_raw) else {
            return Err(INTERNAL.into());
        };
        if from > data.len() {
            return Err(INTERNAL.into());
        }
        let n = data.len().saturating_sub(from);
        turn.charge(n / 64);

        match dec.decode(data, from).map_err(|_| HEAP)? {
            Ok(ChunkStep { done, next, runs }) => {
                let mut list_items = Vec::new();
                list_items.try_reserve_exact(runs.len()).map_err(|_| HEAP)?;
                for idx in runs {
                    list_items.push(Value::int(i64::try_from(idx).map_err(|_| INTERNAL)?));
                }
                let list =
                    List::try_build(list_items.len(), list_items.into_iter()).map_err(|_| HEAP)?;
                let runs_val = Value::try_list(list).map_err(|_| HEAP)?;
                let state_val = self.store_chunk_state(chunk_ty, done, next, runs_val, &dec)?;
                Value::try_result(true, state_val).map_err(|_| HEAP.into())
            }
            Err(err) => {
                let mut msg = Sink {
                    text: String::new(),
                    full: false,
                };
                write!(msg, "{} {}", err.code(), err.text()).map_err(|_| HEAP)?;
                let text = Value::try_owned_string(msg.text).map_err(|_| HEAP)?;
                let Some(kit) = &self.error_kit else {
                    return Value::try_result(false, text).map_err(|_| HEAP.into());
                };
                let code = self.optional(Some(Value::int(err.code())))?;
                let kind = if err.code() == 413 || err.code() == 431 {
                    "http.too_large"
                } else {
                    "http.protocol"
                };
                Ok(kit.system_failure(kind, text, Some(code), None, &self.call_place()?)?)
            }
        }
    }

    fn http_chunk_read(&self, start: usize) -> Result<Value, Fault> {
        let chunk_ty = self.find_struct("HttpWire.Chunk", CHUNK_FIELDS)?;
        let mut dec = self.load_chunk_state(chunk_ty, self.arg(start, 0)?)?;
        let bytes = self.arg(start, 1)?.as_int().ok_or(WRONG_TAG)?;
        let Ok(bytes_u64) = u64::try_from(bytes) else {
            return Err(INTERNAL.into());
        };
        if !dec.skip(bytes_u64) {
            return Err(INTERNAL.into());
        }
        let empty = Value::try_list(List::new()).map_err(|_| HEAP)?;
        self.store_chunk_state(chunk_ty, false, 0, empty, &dec)
    }

    fn http_net_step(
        &mut self,
        op: Http,
        call: &Call<'_>,
        wait: Option<NetWait>,
        units: &mut usize,
    ) -> Result<Step, Fault> {
        match op {
            Http::ReadResponse => self.http_read_response(call, wait, units),
            Http::Idle => self.http_idle(call, wait),
            Http::CleanEof => {
                let id = call.id(SOCKET)?;
                let clean = self
                    .net
                    .find(id)
                    .is_some_and(|_| call.port.tls().is_none_or(|tls| tls.clean_eof(id)));
                Ok(Step::Done(Value::bool(clean)))
            }
            Http::CloseWrite => {
                let id = call.id(SOCKET)?;
                if let Some(socket) = self.net.find(id) {
                    socket.request_half_close(call.port);
                }
                Ok(Step::Done(Value::void()))
            }
            Http::ConnectContext => {
                let tls = call.port.tls().ok_or(INTERNAL)?;
                let ctx_arg = &call.args[2];
                let ctx_key = ctx_arg
                    .resource_key()
                    .filter(|_| ctx_arg.resource_name() == Some(TLS_CONTEXT))
                    .ok_or(WRONG_TAG)?;
                let context = self.net.find_context(ctx_key.generation).ok_or(INTERNAL)?;
                let http1_ok = context.alpn.is_empty()
                    || (context.alpn.len() == 1
                        && context.alpn.first().map(String::as_str) == Some("http/1.1"));
                if !http1_ok {
                    self.note = Some(
                        "std/http speaks only HTTP/1.1, so the alpn of its TLS.Context must be [] or [\"http/1.1\"]"
                            .into(),
                    );
                    return Err(Fault {
                        code: Code::RuntimeTlsContextAlpn,
                        at: At::Offset(3),
                    });
                }
                self.tls_connect(tls, call, wait)
            }
            Http::EncodeRequest | Http::Chunked | Http::Chunk | Http::ChunkRead => {
                Err(INTERNAL.into())
            }
        }
    }

    fn http_idle(&mut self, call: &Call<'_>, wait: Option<NetWait>) -> Result<Step, Fault> {
        let deadline = match call.deadline(1, &wait)? {
            Ok(deadline) => deadline,
            Err(step) => return Ok(step),
        };
        let id = call.id(SOCKET)?;
        let Some(socket) = self.net.find(id) else {
            return Ok(SOCKET_CLOSED);
        };
        let has_turn = socket.enter(Side::Read, call.task)?;
        if !has_turn {
            return Ok(Step::Park(NetWait::new(id, Side::Read, deadline, false)));
        }
        if !socket.input.pending().is_empty() || socket.input.end.is_some() {
            return Ok(Step::Ok(Value::bool(false)));
        }
        match call.port.probe(id) {
            Ok(None) if wait.as_ref().is_some_and(NetWait::expired) => {
                Ok(Step::Ok(Value::bool(true)))
            }
            Ok(None) => {
                let mut parked = NetWait::new(id, Side::Read, deadline, true);
                parked.probing = true;
                Ok(Step::Park(parked))
            }
            Ok(Some(idle)) => Ok(Step::Ok(Value::bool(idle))),
            Err(_) => Ok(Step::Ok(Value::bool(false))),
        }
    }

    #[allow(clippy::disallowed_methods, reason = "exact capacity reserved")]
    fn http_read_response(
        &mut self,
        call: &Call<'_>,
        wait: Option<NetWait>,
        units: &mut usize,
    ) -> Result<Step, Fault> {
        let head_only = call.args[1].as_bool().ok_or(WRONG_TAG)?;
        let limit_raw = call.int(2)?;
        let Ok(limit) = u64::try_from(limit_raw).map(|l| if l < 1 { None } else { Some(l) }) else {
            return Err(INTERNAL.into());
        };
        let Some(limit) = limit else {
            return Err(INTERNAL.into());
        };
        let deadline = match call.deadline(3, &wait)? {
            Ok(deadline) => deadline,
            Err(step) => return Ok(step),
        };
        let id = call.id(SOCKET)?;
        let header_ty = self.find_struct("HttpWire.Header", HEADER_FIELDS)?.clone();
        let response_ty = self
            .find_struct("HttpWire.ResponseHead", RESPONSE_HEAD_FIELDS)?
            .clone();
        let Some(socket) = self.net.find(id) else {
            return Ok(SOCKET_CLOSED);
        };
        let has_turn = socket.enter(Side::Read, call.task)?;
        let mut parked = NetWait::new(id, Side::Read, deadline, has_turn);
        if !has_turn {
            return Ok(Step::Park(parked));
        }
        let mut scan = wait.map(|wait| wait.head_scan).unwrap_or_default();

        loop {
            let pending = socket.input.pending();
            let before = scan.scanned();
            let complete = scan.advance(pending);
            *units = units.saturating_add((scan.scanned() / 64).saturating_sub(before / 64));
            if let Err(err) = complete {
                socket
                    .input
                    .consume(pending.len().min(MAX_HEAD.saturating_add(1)));
                return Ok(Step::Done(self.http_error(err)?));
            }
            if complete == Ok(true) {
                let window = scan.scanned();
                let slice = pending.get(..window).unwrap_or_default();
                match parse_response_head(slice).map_err(|_| HEAP)? {
                    HeadParse::Ok { used, mut head } => {
                        let closes = match apply_response_framing(&mut head, head_only, limit) {
                            Ok(closes) => closes,
                            Err(err) => {
                                socket.input.consume(used);
                                return Ok(Step::Done(self.http_error(err)?));
                            }
                        };
                        let mut header_vals = Vec::new();
                        header_vals
                            .try_reserve_exact(head.fields.len())
                            .map_err(|_| HEAP)?;
                        *units = units
                            .saturating_add(head.fields.len())
                            .saturating_add(window / 64);
                        for field in &head.fields {
                            let name_s = lower_name_to_string(field.name).map_err(|_| HEAP)?;
                            let val_s = latin1_to_string(field.value).map_err(|_| HEAP)?;
                            let h = Value::try_struct(
                                &header_ty,
                                [
                                    Value::try_owned_string(name_s).map_err(|_| HEAP)?,
                                    Value::try_owned_string(val_s).map_err(|_| HEAP)?,
                                ]
                                .into_iter(),
                            )
                            .map_err(|_| HEAP)?;
                            header_vals.push(h);
                        }
                        let headers_list =
                            List::try_build(header_vals.len(), header_vals.into_iter())
                                .map_err(|_| HEAP)?;
                        let headers_val = Value::try_list(headers_list).map_err(|_| HEAP)?;
                        let status = head.status;
                        let length = if head.frame == Frame::Length {
                            i64::try_from(head.length).unwrap_or(i64::MAX)
                        } else {
                            0
                        };
                        let chunked = head.frame == Frame::Chunked;
                        let until_close = head.frame == Frame::Close;

                        socket.input.consume(used);
                        let buffered =
                            i64::try_from(socket.input.pending().len()).unwrap_or(i64::MAX);
                        let ended = socket.input.end.is_some();

                        let record = Value::try_struct(
                            &response_ty,
                            [
                                Value::int(status),
                                headers_val,
                                Value::int(length),
                                Value::bool(chunked),
                                Value::bool(until_close),
                                Value::bool(closes),
                                Value::int(buffered),
                                Value::bool(ended),
                            ]
                            .into_iter(),
                        )
                        .map_err(|_| HEAP)?;
                        return Ok(Step::Ok(record));
                    }
                    HeadParse::Error(err) => {
                        socket.input.consume(window);
                        return Ok(Step::Done(self.http_error(err)?));
                    }
                    HeadParse::Incomplete => return Err(INTERNAL.into()),
                }
            }
            if let Some(end) = &socket.input.end {
                let step = match end {
                    End::Failed(err) => Step::System(READ_FAILED, copy_net_error(err)?, None),
                    End::Eof if pending.is_empty() => {
                        Step::Fail("net.eof", "network: end of input")
                    }
                    End::Eof => Step::Fail(
                        "http.closed",
                        "http: connection closed before the response was complete",
                    ),
                };
                socket.input.consume(scan.scanned());
                return Ok(step);
            }
            if !socket
                .input
                .fill_room(call.port, id, scan.allowance().min(4096))?
            {
                parked.head_scan = scan;
                return Ok(Step::Park(parked));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oversized_chunk_survives_the_state_record_round_trip() -> Result<(), Code> {
        let vm = Vm::load(include_bytes!(
            "../../../../../fixtures/net/http_client.agcb"
        ))
        .map_err(|_| INTERNAL)?;
        let ty = vm
            .find_struct("HttpWire.Chunk", CHUNK_FIELDS)
            .map_err(|fault| fault.code)?;
        let limit = u64::try_from(i64::MAX).map_err(|_| INTERNAL)?;
        for (prefix, suffix, oversized) in [
            (b"".as_slice(), b"8000000000000000\r\n".as_slice(), true),
            (b"8000000000000000".as_slice(), b"\r\n".as_slice(), true),
            (b"7fffffffffffffff".as_slice(), b"\r\n".as_slice(), false),
        ] {
            let mut decoder = ChunkDecoder::new(limit);
            assert!(matches!(decoder.decode(prefix, 0), Ok(Ok(_))));
            let record = vm
                .store_chunk_state(ty, false, 0, Value::void(), &decoder)
                .map_err(|fault| fault.code)?;
            let mut resumed = vm
                .load_chunk_state(ty, &record)
                .map_err(|fault| fault.code)?;
            let decoded = resumed.decode(suffix, 0);
            if oversized {
                assert!(matches!(decoded, Ok(Err(HttpError::TooLarge))));
            } else {
                assert!(matches!(decoded, Ok(Ok(_))));
                assert_eq!(resumed.remaining, limit);
            }
        }
        Ok(())
    }
}
