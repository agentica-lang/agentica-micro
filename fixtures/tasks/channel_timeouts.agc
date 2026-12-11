def reader(ch: Channel[Int]) -> Void
  case ch.recv(10)
    ok(n) -> puts("unexpected #{n}")
    error(e) -> puts(e.kind)
  end
  puts(ch.recv(1000).unwrap!)
end

def writer(ch: Channel[Int]) -> Void
  case ch.send(2, 10)
    ok(_) -> puts("unexpected send")
    error(e) -> puts(e.kind)
  end
  ch.send(3, 1000).unwrap!
end

def main() -> Void
  ch: Channel[Int] = Channel.new(1)
  t = Task.spawn(&reader, ch)
  Task.sleep(40)
  ch.send(42, 0).unwrap!
  _ = Task.await(t, 900)
  ch.send(1, 0).unwrap!
  s = Task.spawn(&writer, ch)
  Task.sleep(40)
  puts(ch.recv(0).unwrap!)
  Task.await(s)
  Task.sleep(1100)
  puts(ch.recv(0).unwrap!)
end
