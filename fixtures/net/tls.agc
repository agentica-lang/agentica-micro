def check_error(res: Result[TLS.Context]) -> String
  case res
    ok(_) -> "ok"
    error(e) -> "#{e.kind}: #{e.message.split("\n")[0]}"
  end
end

def check_sock(res: Result[TCP.Socket]) -> String
  case res
    ok(_) -> "ok"
    error(e) -> "#{e.kind}: #{e.message.split("\n")[0]}"
  end
end

def main() -> Void
  # Context checks
  puts(check_error(TLS.client_context(TLS.ClientOptions(alpn: [""]))))
  long256 = List.repeat("x", 256).join("")
  puts(check_error(TLS.client_context(TLS.ClientOptions(alpn: [long256]))))
  long255 = List.repeat("x", 255).join("")
  puts(check_error(TLS.client_context(TLS.ClientOptions(alpn: List.repeat(long255, 257)))))
  puts(check_error(TLS.client_context(TLS.ClientOptions(ca_file: "a#{String.from_code(0)}b"))))
  puts(check_error(TLS.client_context(TLS.ClientOptions(cert_file: "c"))))
  puts(check_error(TLS.client_context(TLS.ClientOptions(ca_file: "bad"))))

  ctx = TLS.client_context(TLS.ClientOptions(alpn: ["http/1.1", "h2"])).unwrap!
  IO.inspect(ctx)

  # Connect argument checks
  puts(check_sock(TLS.connect("127.0.0.1", 443, ctx, 0)))
  puts(check_sock(TLS.connect("127.0.0.1", 0, ctx, 100)))
  puts(check_sock(TLS.connect("a#{String.from_code(0)}b", 443, ctx, 100)))
  puts(check_sock(TLS.connect("", 443, ctx, 100)))

  # Handshake failure & timeout
  puts(check_sock(TLS.connect("tls-fail", 443, ctx, 1000)))
  puts(check_sock(TLS.connect("10.255.255.1", 443, ctx, 20)))

  # Cancel during handshake
  pending = Task.spawn do
    TLS.connect("10.255.255.1", 443, ctx, 5000)
  end
  Task.sleep(5)
  Task.cancel(pending)
  puts(Task.await(pending).ok?)

  # Echo + ALPN on TLS and plain sockets
  listener = TCP.listen("127.0.0.1", 0).unwrap!
  port = TCP.local_port(listener)
  server = Task.spawn do
    peer = TCP.accept(listener, 5000).unwrap!
    line = TCP.read_line(peer, 5000).unwrap!
    TCP.send(peer, "#{line}!\n", 5000).unwrap!
    TCP.close(peer)
  end
  sock = TLS.connect("127.0.0.1", port, ctx, 5000).unwrap!
  puts("alpn=#{TLS.alpn(sock)}")
  TCP.send(sock, "hello\n", 5000).unwrap!
  puts(TCP.read_line(sock, 5000).unwrap!)
  TCP.close(sock)
  puts("closed_alpn=#{TLS.alpn(sock)}")
  Task.await(server)

  plain_server = Task.spawn do
    peer = TCP.accept(listener, 5000).unwrap!
    TCP.close(peer)
  end
  plain = TCP.connect("127.0.0.1", port, 5000).unwrap!
  puts("plain_alpn=#{TLS.alpn(plain)}")
  TCP.close(plain)
  Task.await(plain_server)
  TCP.close_listener(listener)
end
