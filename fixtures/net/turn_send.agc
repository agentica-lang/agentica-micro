# The time of a send ends while it waits behind the rest of a cancelled one,
# and that rest is out before the task runs: the socket stays open. Only
# `FakeNet` gives this order, so the output is the rule of upstream's
# `agc_handle_wait`, written by hand.
def send(socket: TCP.Socket) -> Result[Void]
  TCP.send(socket, "x" * 262154, 5000)
end

def drain(socket: TCP.Socket) -> Result[Int]
  Task.sleep(20)
  total = 0
  open = true
  while open
    data = try TCP.recv_bytes(socket, 1048576, 5000)
    total += data.length
    open = !data.empty?
  end
  ok(total)
end

def main() -> Void
  listener = TCP.listen("127.0.0.1", 0).unwrap!
  near = TCP.connect("127.0.0.1", TCP.local_port(listener), 5000).unwrap!
  far = TCP.accept(listener, 5000).unwrap!
  sending = Task.spawn(&send, near)
  drained = Task.spawn(&drain, far)
  Task.sleep(5)
  Task.cancel(sending)
  IO.inspect(TCP.send(near, "late", 14))
  IO.inspect(TCP.send(near, "y", 5000))
  TCP.close(near)
  IO.inspect(Task.await(drained))
  # With every socket closed, the news that is left must not end a wait.
  TCP.close(far)
  TCP.close_listener(listener)
  Task.sleep(5)
  puts("slept")
end
