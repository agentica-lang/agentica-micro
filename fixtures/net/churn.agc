# Many listeners and connections, closed in each way. It waits for a line
# before the work and after it, so a test can count what the work leaves.
def accept(listener: TCP.Listener) -> Result[TCP.Socket]
  TCP.accept(listener, 60000)
end

def line(socket: TCP.Socket) -> Result[String]
  TCP.read_line(socket, 60000)
end

def flood(socket: TCP.Socket) -> Result[Void]
  TCP.send(socket, "x" * 16777216, 60000)
end

def round(_: Int) -> Void
  listener = TCP.listen("localhost", 0).unwrap!
  port = TCP.local_port(listener)
  for _ in 1..5
    near = TCP.connect("localhost", port, 60000).unwrap!
    far = TCP.accept(listener, 60000).unwrap!
    TCP.send(near, "hello\n", 60000).unwrap!
    TCP.read_line(far, 60000).unwrap!
    reading = Task.spawn(&line, near)
    sending = Task.spawn(&flood, near)
    Task.sleep(1)
    Task.cancel(reading)
    Task.cancel(sending)
    TCP.close(near)
  end
  # These no accept takes, and one accept waits when the listener closes.
  for _ in 1..3
    TCP.connect("localhost", port, 60000).unwrap!
  end
  TCP.close_listener(listener)
end

def main() -> Void
  _ = IO.gets()
  puts("ready")
  IO.flush()
  _ = IO.gets()
  for n in 1..20
    Task.await(Task.spawn(&round, n))
  end
  puts("done")
  IO.flush()
  _ = IO.gets()
end
