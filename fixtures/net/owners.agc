# A socket closes when the task that opened it ends: a return, a crash, a
# cancel while it reads. A socket of another task stays open.
def greet(port: Int) -> Void
  socket = TCP.connect("127.0.0.1", port, 5000).unwrap!
  TCP.send(socket, "returned\n", 5000).unwrap!
end

def crash(port: Int) -> Result[Int]
  socket = try TCP.connect("127.0.0.1", port, 5000)
  try TCP.send(socket, "crashed\n", 5000)
  zero = 0
  ok(1 / zero)
end

def hold(port: Int) -> Result[String]
  socket = try TCP.connect("127.0.0.1", port, 5000)
  try TCP.send(socket, "held\n", 5000)
  TCP.read_line(socket, 60000)
end

def borrow(socket: TCP.Socket) -> Result[Void]
  TCP.send(socket, "borrowed\n", 5000)
end

def serve(listener: TCP.Listener) -> TCP.Socket
  socket = TCP.accept(listener, 5000).unwrap!
  IO.inspect(TCP.read_line(socket, 5000))
  socket
end

def main() -> Void
  listener = TCP.listen("127.0.0.1", 0).unwrap!
  port = TCP.local_port(listener)
  returned = Task.spawn(&greet, port)
  IO.inspect(TCP.read_line(serve(listener), 5000))
  Task.await(returned)
  crashed = Task.spawn(&crash, port)
  IO.inspect(TCP.read_line(serve(listener), 5000))
  puts(Task.await(crashed).ok?)
  held = Task.spawn(&hold, port)
  peer = serve(listener)
  IO.inspect(TCP.read_line(peer, 20))
  Task.cancel(held)
  peer = TCP.connect("127.0.0.1", port, 5000).unwrap!
  mine = TCP.accept(listener, 5000).unwrap!
  IO.inspect(Task.await(Task.spawn(&borrow, mine)))
  IO.inspect(TCP.read_line(peer, 5000))
  IO.inspect(TCP.send(mine, "still open\n", 5000))
  IO.inspect(TCP.read_line(peer, 5000))
end
