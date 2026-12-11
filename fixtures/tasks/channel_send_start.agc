def send(ch: Channel[Int]) -> Void
  puts("writer: #{ch.send(2, 1)}")
end

def busy() -> Void
  text = "x" * 67108864
  puts(text.bytesize)
end

def poll(ch: Channel[Int]) -> Void
  puts(ch.recv(0).unwrap!)
  puts("poll: #{ch.send(3, 0)}")
end

def main() -> Void
  ch: Channel[Int] = Channel.new(1)
  ch.send(1, 0).unwrap!
  writer = Task.spawn(&send, ch)
  work = Task.spawn(&busy)
  reader = Task.spawn(&poll, ch)
  Task.await(writer)
  Task.await(work)
  Task.await(reader)
  puts(ch.recv(0).unwrap!)
end
