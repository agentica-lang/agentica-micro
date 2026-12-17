# How opens, accepts and reads end. 10.255.255.1 never answers.
def open(_: Int) -> Result[TCP.Socket]
  TCP.connect("10.255.255.1", 80, 5000)
end

def accept(listener: TCP.Listener) -> Result[String]
  TCP.read_line(try TCP.accept(listener, 5000), 5000)
end

def line(socket: TCP.Socket) -> Result[String]
  TCP.read_line(socket, 20)
end

def greet(listener: TCP.Listener, text: String) -> TCP.Socket
  socket = TCP.connect("127.0.0.1", TCP.local_port(listener), 5000).unwrap!
  TCP.send(socket, text, 5000).unwrap!
  socket
end

def main() -> Void
  listener = TCP.listen("127.0.0.1", 0).unwrap!
  port = TCP.local_port(listener)
  IO.inspect(TCP.connect("10.255.255.1", 80, 20))
  opening = Task.spawn(&open, 0)
  Task.sleep(5)
  Task.cancel(opening)
  puts(Task.await(opening).ok?)

  gone = Task.spawn(&accept, listener)
  first = Task.spawn(&accept, listener)
  second = Task.spawn(&accept, listener)
  Task.sleep(5)
  Task.cancel(gone)
  _a = greet(listener, "one\n")
  _b = greet(listener, "two\n")
  IO.inspect([Task.await(first).unwrap!, Task.await(second).unwrap!].sort)

  near = greet(listener, "unread")
  far = TCP.accept(listener, 5000).unwrap!
  IO.inspect(TCP.remote_address(near))
  IO.inspect(TCP.remote_port(near) == port)
  IO.inspect(TCP.remote_address(far))
  IO.inspect(TCP.remote_port(far) > 0)
  TCP.send_bytes(far, Bytes.from_list([255, 10]).unwrap!, 5000).unwrap!
  IO.inspect(TCP.read_line(near, 5000))
  # A close with input not read resets the connection.
  TCP.send(far, "line\nrest", 5000).unwrap!
  IO.inspect(TCP.read_line(near, 5000))
  TCP.close(far)
  IO.inspect(TCP.remote_port(far))
  IO.inspect(TCP.read_line(near, 5000))
  IO.inspect(TCP.recv_bytes(near, 10))
  IO.inspect(TCP.recv_bytes(near, 10))
  IO.inspect(TCP.read_line(near, 5000))

  c = greet(listener, "")
  _c = TCP.accept(listener, 5000).unwrap!
  one = Task.spawn(&line, c)
  other = Task.spawn(&line, c)
  IO.inspect(Task.await(one))
  IO.inspect(Task.await(other))

  waiting = Task.spawn(&accept, listener)
  Task.sleep(5)
  TCP.close_listener(listener)
  IO.inspect(Task.await(waiting))
  IO.inspect(TCP.accept(listener, 5000))
  IO.inspect(TCP.local_port(listener) == port)
  puts(TCP.connect("127.0.0.1", port, 5000).ok?)
end
