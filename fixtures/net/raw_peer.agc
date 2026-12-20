## The raw WebSocket peer for the micro socket proof: a TCP server on 127.0.0.1 and a free port, which it says
## on its first line (`listening on PORT`). It accepts one client, answers its handshake (always `ok`), and then
## runs the script it got as program arguments, one operation each:
##
##   expect       reads one frame of the client and prints `frame op=N fin=B masked=B payload=HEX`
##   echo         reads one frame of the client and writes it back as one whole, unmasked text frame
##                with the same payload; prints the frame line too, like `expect`
##   send HEX     writes these bytes (spaces in HEX are ignored)
##   expect-eof   prints `eof` when the client closes its end (it reads and drops what comes first)
##   wait         reads until the client closes its end
##   close        closes the socket
##
## Adapted from `websocket-client/specs/fixtures/raw_peer.agc` of agentica-lang/packages for the micro profile:
## the accept is the pure `sha1`/`base64` packages (no `OpenSSL.Digest`/`Base64` builtin), the hex is written
## here, and the handshake modes and frame-filling operations of the original are not ported. The frame parser
## is written apart from `websocket-client-micro` on purpose: it is the peer's own reading of RFC 6455.

import Sha1 from "pkg/sha1/sha1"
import Base64Pure from "pkg/base64/base64"

private

GUID = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11"
STEP_MS = 10_000
KEY_HEADER = "sec-websocket-key:"

struct Frame
  op: Int
  fin: Bool
  masked: Bool
  key: Bytes
  payload: Bytes
end

def read_exact(socket: TCP.Socket, count: Int) -> Result[Bytes]
  parts: List[Bytes] = []
  have = 0
  while have < count
    chunk = try TCP.recv_bytes(socket, count - have, STEP_MS)
    return error("the client closed") if chunk.empty?

    parts = parts.push(chunk)
    have = have + chunk.size
  end

  ok(Bytes.concat(parts))
end

def read_key(socket: TCP.Socket) -> Result[String]
  key = ""
  while true
    line = try TCP.read_line(socket, STEP_MS)
    break if line.empty?

    if line.downcase.start_with?(KEY_HEADER)
      key = line.slice(KEY_HEADER.length, line.length - KEY_HEADER.length).strip
    end
  end

  ok(key)
end

def answer(key: String) -> Bytes
  accept = Base64Pure.encode(Sha1.digest("#{key}#{GUID}".bytes))
  "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: #{accept}\r\n\r\n".bytes
end

# A 126/127 length, big-endian in `count` bytes, read by hand: `Binary.read_u16_be` (which wraps through
# `Int.wrap_uint16`) is outside the micro profile.
def be_length(bytes: Bytes) -> Int
  value = 0
  for byte in bytes
    value = value.shift_left(8).bit_or(byte)
  end

  value
end

def read_frame(socket: TCP.Socket) -> Result[Frame]
  head = try read_exact(socket, 2)
  length = head[1] % 128
  if length == 126
    length = be_length(try read_exact(socket, 2))
  end

  if length == 127
    length = be_length(try read_exact(socket, 8))
  end

  masked = head[1] >= 128
  key = "".bytes
  if masked
    key = try read_exact(socket, 4)
  end

  data = try read_exact(socket, length)
  payload = data
  if masked
    mask = key.to_a
    plain: List[Int] = []
    place = 0
    for byte in data
      plain = plain.push(byte.bit_xor(mask[place % 4]))
      place = place + 1
    end

    payload = Bytes.from_list(plain).unwrap!
  end

  ok(Frame(op: head[0] % 16, fin: head[0] >= 128, masked: masked, key: key, payload: payload))
end

# Hex of some bytes, and the bytes of a hex text, in plain Agentica (no digest builtin on micro).
def hex(data: Bytes) -> String
  digits = "0123456789abcdef".bytes
  out: List[Int] = []
  for i in 0...data.size
    byte = data.at(i)
    out = out.push(digits.at(byte.shift_right(4)))
    out = out.push(digits.at(byte.bit_and(15)))
  end

  String.from_bytes(Bytes.from_list(out).unwrap!).unwrap!
end

def hex_value(code: Int) -> Int
  return code - 48 if code >= 48 and code <= 57
  return code - 87 if code >= 97 and code <= 102

  code - 55
end

def bytes_of(text: String) -> Bytes
  codes = text.bytes
  out: List[Int] = []
  i = 0
  while i < codes.size
    out = out.push(hex_value(codes.at(i)).shift_left(4).bit_or(hex_value(codes.at(i + 1))))
    i = i + 2
  end

  Bytes.from_list(out).unwrap!
end

# A whole unmasked text frame of `payload`, with the shortest length form, the 127 form written byte by byte.
def text_frame(payload: Bytes) -> Bytes
  size = payload.size
  return Bytes.concat([Bytes.from_list([129, size]).unwrap!, payload]) if size < 126

  if size < 65_536
    return Bytes.concat([
      Bytes.from_list([129, 126, size.shift_right(8).bit_and(255), size.bit_and(255)]).unwrap!,
      payload,
    ])
  end

  head: List[Int] = [129, 127]
  for shift in [56, 48, 40, 32, 24, 16, 8, 0]
    head = head.push(size.shift_right(shift).bit_and(255))
  end

  Bytes.concat([Bytes.from_list(head).unwrap!, payload])
end

def until_eof(socket: TCP.Socket) -> Result[Void]
  while true
    chunk = try TCP.recv_bytes(socket, 4096, STEP_MS)
    break if chunk.empty?
  end

  ok()
end

def play(socket: TCP.Socket, op: List[String]) -> Result[Void]
  case op[0]
    "send" -> TCP.send_bytes(socket, bytes_of(op[1]), STEP_MS)
    "echo" ->
      frame = try read_frame(socket)
      puts("frame op=#{frame.op} fin=#{frame.fin} masked=#{frame.masked} payload=#{hex(frame.payload)}")
      IO.flush()
      TCP.send_bytes(socket, text_frame(frame.payload), STEP_MS)
    "expect" ->
      frame = try read_frame(socket)
      puts("frame op=#{frame.op} fin=#{frame.fin} masked=#{frame.masked} payload=#{hex(frame.payload)}")
      IO.flush()
      ok()
    "expect-eof" ->
      try until_eof(socket)
      puts("eof")
      IO.flush()
      ok()
    "wait" -> until_eof(socket)
    "close" ->
      TCP.close(socket)
      ok()
    _ -> error("unknown operation #{op[0]}")
  end
end

def run(listener: TCP.Listener, script: List[List[String]]) -> Result[Void]
  socket = try TCP.accept(listener, STEP_MS)
  try TCP.send_bytes(socket, answer(try read_key(socket)), STEP_MS)
  for op in script
    try play(socket, op)
  end

  TCP.close(socket)
  ok()
end

def main() -> Void
  listener = TCP.listen("127.0.0.1", 0).unwrap!
  puts("listening on #{TCP.local_port(listener)}")
  IO.flush()
  script = System.args().map do |line| line.split(" ") end
  case run(listener, script)
    ok(_) -> nil
    error(e) -> puts("raw peer: #{e.message}")
  end
end
