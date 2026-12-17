# The write buffer: its limit, the order of a write and a send, and a flush that
# ends, runs out of time, is cancelled or goes on after the close. What a close
# leaves in the buffer still goes out.
struct Job
  socket: TCP.Socket
  text: String
end

def push(job: Job) -> Result[Void]
  TCP.write(job.socket, job.text, 5000)
end

def send(job: Job) -> Result[Void]
  TCP.send(job.socket, job.text, 5000)
end

def flush(socket: TCP.Socket) -> Result[Void]
  TCP.flush(socket, 5000)
end

def flush_soon(socket: TCP.Socket) -> Result[Void]
  TCP.flush(socket, 30)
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
  a = pair(listener)
  IO.inspect(TCP.write(a[0], "one\n", 5000))
  IO.inspect(TCP.write_bytes(a[0], "two\n".bytes, 5000))
  IO.inspect(TCP.send(a[0], "three\n", 5000))
  IO.inspect(TCP.flush(a[0], 5000))
  IO.inspect(TCP.read_line(a[1], 5000))
  IO.inspect(TCP.read_line(a[1], 5000))
  IO.inspect(TCP.read_line(a[1], 5000))

  big = "x" * 16777216
  IO.inspect(TCP.write_limit(a[0], 1023))
  IO.inspect(TCP.write_limit(a[0], 16777216))
  IO.inspect(TCP.write(a[0], big, 5000))
  IO.inspect(TCP.write_limit(a[0], 1024))
  over = Task.spawn(&push, Job(socket: a[0], text: "y"))
  Task.sleep(5)
  counted = Task.spawn(&count, a[1])
  IO.inspect(Task.await(over))
  IO.inspect(TCP.write(a[0], "last", 5000))
  TCP.close(a[0])
  IO.inspect(Task.await(counted))

  b = pair(listener)
  sending = Task.spawn(&send, Job(socket: b[0], text: big))
  Task.sleep(5)
  Task.cancel(sending)
  IO.inspect(TCP.write(b[0], "late", 5))
  counted = Task.spawn(&count, b[1])
  IO.inspect(TCP.write(b[0], "after", 5000))
  IO.inspect(TCP.flush(b[0], 5000))
  TCP.close(b[0])
  IO.inspect(Task.await(counted))

  c = pair(listener)
  TCP.write_limit(c[0], 16777216).unwrap!
  TCP.write(c[0], big, 5000).unwrap!
  IO.inspect(TCP.flush(c[0], 20))
  IO.inspect(TCP.write(c[0], "x", 5000))

  d = pair(listener)
  TCP.write_limit(d[0], 16777216).unwrap!
  TCP.write(d[0], big, 5000).unwrap!
  cancelled = Task.spawn(&flush, d[0])
  closed = Task.spawn(&flush, d[0])
  Task.sleep(5)
  Task.cancel(cancelled)
  TCP.close(d[0])
  IO.inspect(TCP.flush(d[0], 5000))
  counted = Task.spawn(&count, d[1])
  IO.inspect(Task.await(closed))
  IO.inspect(Task.await(counted))

  # The close of a socket whose flush then runs out of time drops the rest.
  e = pair(listener)
  TCP.write_limit(e[0], 16777216).unwrap!
  TCP.write(e[0], big, 5000).unwrap!
  closed = Task.spawn(&flush_soon, e[0])
  Task.sleep(5)
  TCP.close(e[0])
  TCP.close(e[0])
  IO.inspect(Task.await(closed))
  puts(count(e[1]).unwrap! < 16777216)
end
