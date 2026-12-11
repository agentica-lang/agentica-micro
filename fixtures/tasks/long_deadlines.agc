struct Reader
  channel: Channel[Int]
  timeout: Int
end

def receive(reader: Reader) -> Void
  case reader.channel.recv(reader.timeout)
    ok(_) -> System.exit(1)
    error(_) -> puts(reader.timeout)
  end
end

def main() -> Void
  ch: Channel[Int] = Channel.new(1)
  later = Task.spawn(&receive, Reader(channel: ch, timeout: 11000000000000))
  earlier = Task.spawn(&receive, Reader(channel: ch, timeout: 10000000000000))
  Task.await(later)
  Task.await(earlier)
end
