# A wait for the write buffer ends when its bytes are out, or fail, whatever the
# other tasks do to the socket before it runs again. The C VM prints this with
# one scheduler (`--schedulers 1`).
def flush(socket: TCP.Socket) -> Result[Void]
  TCP.flush(socket, 5000)
end

def send(socket: TCP.Socket) -> Result[Void]
  TCP.send(socket, "z", 5000)
end

def leave(socket: TCP.Socket) -> Void
  _ = TCP.read_line(socket, 5000)
  TCP.close(socket)
end

def drain(socket: TCP.Socket) -> Void
  open = true
  while open
    open = !TCP.recv_bytes(socket, 1048576, 5000).unwrap!.empty?
  end
end

def pair(listener: TCP.Listener, unsent: Int) -> List[TCP.Socket]
  near = TCP.connect("127.0.0.1", TCP.local_port(listener), 5000).unwrap!
  far = TCP.accept(listener, 5000).unwrap!
  TCP.write_limit(near, 16777216).unwrap!
  TCP.write(near, "x" * unsent, 5000).unwrap!
  [near, far]
end

# The answer of the peer comes with the last bytes out, and its reader closes.
def acked(listener: TCP.Listener, wait: Fn[TCP.Socket, Result[Void]]) -> Void
  ends = pair(listener, 262145)
  waiting = Task.spawn(wait, ends[0])
  leaving = Task.spawn(&leave, ends[0])
  Task.sleep(5)
  TCP.recv_bytes(ends[1], 1048576, 5000).unwrap!
  TCP.send(ends[1], "ack\n", 5000).unwrap!
  IO.inspect(Task.await(waiting))
  Task.await(leaving)
end

# Another task writes in each turn, so there is always something new to send.
def busy(listener: TCP.Listener, wait: Fn[TCP.Socket, Result[Void]]) -> Void
  ends = pair(listener, 262145)
  waiting = Task.spawn(wait, ends[0])
  drained = Task.spawn(&drain, ends[1])
  text = "y" * 262145
  turns = 0
  while Task.alive?(waiting) && turns < 200
    TCP.write(ends[0], text, 5000).unwrap!
    Task.sleep(0)
    turns += 1
  end
  puts(turns < 200)
  IO.inspect(Task.await(waiting))
  TCP.close(ends[0])
  Task.await(drained)
end

# The last bytes go out between two writes of one turn, and the second one has
# more than the peer takes.
def between(listener: TCP.Listener) -> Void
  ends = pair(listener, 262145)
  text = "y" * 262145
  waiting = Task.spawn(&flush, ends[0])
  Task.sleep(5)
  TCP.recv_bytes(ends[1], 100, 5000).unwrap!
  TCP.write(ends[0], "a", 5000).unwrap!
  TCP.write(ends[0], text, 5000).unwrap!
  IO.inspect(Task.await(waiting))
  TCP.close(ends[0])
  TCP.close(ends[1])
end

# The peer goes with bytes left, and the reader closes.
def failed(listener: TCP.Listener, wait: Fn[TCP.Socket, Result[Void]]) -> Void
  ends = pair(listener, 16777216)
  waiting = Task.spawn(wait, ends[0])
  leaving = Task.spawn(&leave, ends[0])
  Task.sleep(5)
  TCP.close(ends[1])
  case Task.await(waiting)
    ok(_) -> puts("ok")
    error(e) -> puts(e.message.start_with?("could not write to the stream"))
  end
  Task.await(leaving)
end

def main() -> Void
  listener = TCP.listen("127.0.0.1", 0).unwrap!
  acked(listener, &flush)
  acked(listener, &send)
  busy(listener, &flush)
  busy(listener, &send)
  between(listener)
  failed(listener, &flush)
  failed(listener, &send)
end
