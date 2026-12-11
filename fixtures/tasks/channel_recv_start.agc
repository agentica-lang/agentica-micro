def receive(ch: Channel[Int]) -> Void
  puts("reader: #{ch.recv(1)}")
end

def busy() -> Void
  text = "x" * 67108864
  puts(text.bytesize)
end

def send(ch: Channel[Int]) -> Void
  ch.send(42, 0).unwrap!
  puts("poll: #{ch.recv(0)}")
end

def main() -> Void
  ch: Channel[Int] = Channel.new(1)
  reader = Task.spawn(&receive, ch)
  work = Task.spawn(&busy)
  writer = Task.spawn(&send, ch)
  Task.await(reader)
  Task.await(work)
  Task.await(writer)
end
