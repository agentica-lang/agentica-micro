# Two sockets wait at once, and what ends a wait: data, the time, a close by
# another task, a peer that closes early, a cancel.
def line(socket: TCP.Socket) -> Result[String]
  TCP.read_line(socket, 5000)
end

def pair(listener: TCP.Listener) -> List[TCP.Socket]
  near = TCP.connect("127.0.0.1", TCP.local_port(listener), 5000).unwrap!
  [near, TCP.accept(listener, 5000).unwrap!]
end

def main() -> Void
  listener = TCP.listen("127.0.0.1", 0).unwrap!
  a = pair(listener)
  b = pair(listener)
  first = Task.spawn(&line, a[0])
  second = Task.spawn(&line, b[0])
  behind = Task.spawn(&line, a[0])
  Task.sleep(5)
  TCP.send(b[1], "to b\n", 5000).unwrap!
  IO.inspect(Task.await(second))
  Task.cancel(first)
  TCP.send(a[1], "to a\nleft", 5000).unwrap!
  IO.inspect(Task.await(behind))
  IO.inspect(TCP.read_line(a[0], 20))
  IO.inspect(TCP.read_line(a[1], 5000))
  IO.inspect(TCP.recv_bytes(a[0], 10))

  waiting = Task.spawn(&line, b[0])
  behind = Task.spawn(&line, b[0])
  Task.sleep(5)
  TCP.close(b[0])
  IO.inspect(Task.await(waiting))
  IO.inspect(Task.await(behind))
  IO.inspect(TCP.recv_bytes(b[1], 10))

  c = pair(listener)
  TCP.send(c[1], "no end", 5000).unwrap!
  TCP.close(c[1])
  IO.inspect(TCP.read_line(c[0], 5000))
  IO.inspect(TCP.read_line(c[0], 5000))
  IO.inspect(TCP.accept(listener, 20))
  refused = TCP.connect("127.0.0.1", 1, 5000)
  case refused
    ok(_) -> puts("connected")
    error(e) -> puts("#{e.kind} #{e}")
  end
end
