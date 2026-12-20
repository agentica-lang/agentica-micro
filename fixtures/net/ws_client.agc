## The WebSocket client of the micro socket proof: connects to `ws://127.0.0.1:PORT/` (the port is the first
## program argument), sends a short text message and a 200-byte one (the 16-bit length form), prints what it
## gets back for each, and closes.

import WebSocket from "pkg/websocket-client-micro/websocket"

def main() -> Void
  port = System.args()[0]
  ws = WebSocket.connect("ws://127.0.0.1:#{port}/").unwrap!
  WebSocket.send_text(ws, "hello micro").unwrap!
  case WebSocket.receive(ws).unwrap!
    WebSocket.Message.Text(text) -> puts("got #{text}")
    WebSocket.Message.Binary(data) -> puts("got #{data.size} bytes")
    WebSocket.Message.Close(code, reason) -> puts("closed #{code} #{reason}")
  end

  WebSocket.send_text(ws, "x" * 200).unwrap!
  case WebSocket.receive(ws).unwrap!
    WebSocket.Message.Text(text) -> puts("got2 #{text.size} #{text.slice(0, 3)}")
    WebSocket.Message.Binary(data) -> puts("got2 #{data.size} bytes")
    WebSocket.Message.Close(code, reason) -> puts("closed #{code} #{reason}")
  end

  WebSocket.close(ws).unwrap!
  puts("client done")
end
