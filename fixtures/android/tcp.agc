def echo(listener: TCP.Listener) -> Void
  socket = TCP.accept(listener, 2000).unwrap!
  line = TCP.read_line(socket, 2000).unwrap!
  TCP.send(socket, line + "\n", 2000).unwrap!
end

def result(answer: Result[String]) -> Void
  case answer
    ok(line) -> puts(line)
    error(e) -> puts(e.kind)
  end
end

def main() -> Void
  case TCP.connect("", 80, 2000)
    ok(socket) -> TCP.close(socket)
    error(e) -> puts(e.kind)
  end
  listener = TCP.listen("127.0.0.1", 0).unwrap!
  port = TCP.local_port(listener)
  task = Task.spawn(&echo, listener)
  client = TCP.connect("127.0.0.1", port, 2000).unwrap!
  TCP.send(client, "echo\n", 2000).unwrap!
  result(TCP.read_line(client, 2000))
  Task.await(task)
  result(TCP.read_line(client, 2000))

  client = TCP.connect("127.0.0.1", port, 2000).unwrap!
  peer = TCP.accept(listener, 2000).unwrap!
  result(TCP.read_line(client, 50))
  TCP.close(peer)
  TCP.close_listener(listener)
  listener = TCP.listen("127.0.0.1", port).unwrap!
  TCP.close_listener(listener)
  case TCP.connect("127.0.0.1", port, 2000)
    ok(socket) -> TCP.close(socket)
    error(e) -> puts(e.kind)
  end
  listener = TCP.listen("127.0.0.1", 0).unwrap!
  _client = TCP.connect("127.0.0.1", TCP.local_port(listener), 2000).unwrap!
end
