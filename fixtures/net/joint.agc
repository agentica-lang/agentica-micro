# One task waits for standard input and another for a socket, so a line of
# either must end the wait. It prints the port to connect to.
def ask() -> Void
  IO.inspect(IO.gets())
end

def serve(listener: TCP.Listener) -> Void
  socket = TCP.accept(listener, 60000).unwrap!
  IO.inspect(TCP.read_line(socket, 60000))
  IO.inspect(TCP.read_line(socket, 60000))
end

def main() -> Void
  listener = TCP.listen("127.0.0.1", 0).unwrap!
  puts(TCP.local_port(listener))
  asking = Task.spawn(&ask)
  serving = Task.spawn(&serve, listener)
  Task.await(asking)
  Task.await(serving)
end
