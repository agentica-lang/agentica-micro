struct Reader
  channel: Channel[Int]
  id: Int
end

def receive(reader: Reader) -> Void
  case reader.channel.recv(100)
    ok(_) -> System.exit(1)
    error(e) if e.kind == "channel.timeout" -> puts(reader.id)
    error(_) -> System.exit(1)
  end
end

def main() -> Void
  ch: Channel[Int] = Channel.new(1)
  i = 0
  while i < 32768
    _ = Task.spawn(&receive, Reader(channel: ch, id: i))
    i += 1
  end

  Task.sleep(1000)
  puts(Task.pending_count())
end
