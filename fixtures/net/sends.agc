# Sends larger than the system's buffers, the turn to write, the rest of a
# cancelled send, and a line over the limit.
struct Job
  socket: TCP.Socket
  text: String
end

def send(job: Job) -> Result[Void]
  TCP.send(job.socket, job.text, 5000)
end

def count(socket: TCP.Socket) -> Result[Int]
  total = 0
  open = true
  while open
    data = try TCP.recv_bytes(socket, 1048576, 5000)
    total += data.length
    open = !data.empty?
  end
  ok(total)
end

def pair(listener: TCP.Listener) -> List[TCP.Socket]
  near = TCP.connect("127.0.0.1", TCP.local_port(listener), 5000).unwrap!
  [near, TCP.accept(listener, 5000).unwrap!]
end

def main() -> Void
  listener = TCP.listen("127.0.0.1", 0).unwrap!
  big = "x" * 16777216

  a = pair(listener)
  sending = Task.spawn(&send, Job(socket: a[0], text: big))
  Task.sleep(5)
  Task.cancel(sending)
  IO.inspect(TCP.send(a[0], "late", 5))
  counted = Task.spawn(&count, a[1])
  IO.inspect(TCP.send_bytes(a[0], "after".bytes, 5000))
  TCP.close(a[0])
  IO.inspect(Task.await(counted))

  b = pair(listener)
  IO.inspect(TCP.send(b[0], big, 20))
  IO.inspect(TCP.send(b[0], "x", 5000))

  c = pair(listener)
  sending = Task.spawn(&send, Job(socket: c[0], text: big))
  IO.inspect(TCP.read_line(c[1], 5000))
  IO.inspect(TCP.read_line(c[1], 5000))
  IO.inspect(TCP.connect("", 80, 5000))

  # The news that wakes this task comes before that of the send it cancels.
  d = pair(listener)
  signal = pair(listener)
  Task.spawn(&send, Job(socket: signal[0], text: "go\n"))
  sending = Task.spawn(&send, Job(socket: d[0], text: big))
  IO.inspect(TCP.read_line(signal[1], 5000))
  Task.cancel(sending)
  Task.spawn(&count, d[1])
  IO.inspect(TCP.send(d[0], "after", 5000))
end
