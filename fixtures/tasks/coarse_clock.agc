def receive(ch: Channel[Int]) -> Void
  case ch.recv(1000)
    ok(n) -> puts(n)
    error(e) -> puts(e.kind)
  end
end

def send(ch: Channel[Int]) -> Void
  case ch.send(42, 1000)
    ok(_) -> puts("sent")
    error(e) -> puts(e.kind)
  end
end

def sleeper() -> Void
  Task.sleep(2000)
end

def main() -> Void
  ch: Channel[Int] = Channel.new(1)
  ms = System.args()[1].to_i!()
  case System.args()[0]
    "recv" -> _ = ch.recv(ms)
    "twice" ->
      _ = ch.recv(1000)
      _ = ch.recv(1000)
    "callback" ->
      [1].each do |_|
        _ = ch.recv(1000)
      end
    "send" ->
      ch.send(1, 0).unwrap!
      _ = ch.send(2, ms)
    "await" ->
      t = Task.spawn(&sleeper)
      _ = Task.await(t, ms)
      Task.await(t)
    "reader" ->
      t = Task.spawn(&receive, ch)
      Task.sleep(0)
      Task.sleep(ms)
      ch.send(42, 0).unwrap!
      Task.await(t)
    _ ->
      ch.send(1, 0).unwrap!
      t = Task.spawn(&send, ch)
      Task.sleep(0)
      Task.sleep(ms)
      _ = ch.recv(0)
      Task.await(t)
  end
end
