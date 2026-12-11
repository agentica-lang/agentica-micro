struct SendArgs
  ch: Channel[Int]
  v: Int
  log: Channel[String]
end

struct RecvArgs
  ch: Channel[Int]
  id: Int
  log: Channel[String]
end

def sender(a: SendArgs) -> Void
  puts("sender #{a.v} before")
  case a.ch.send(a.v, 5000)
    ok(_) -> puts("sender #{a.v} ok")
    error(e) -> puts("sender #{a.v} err: #{e.kind} #{e.message}")
  end
  _ = a.log.send("s#{a.v}", 5000)
end

def receiver(a: RecvArgs) -> Void
  puts("receiver #{a.id} before")
  case a.ch.recv(5000)
    ok(v) -> puts("receiver #{a.id} got #{v}")
    error(e) -> puts("receiver #{a.id} err: #{e.kind} #{e.message}")
  end
  _ = a.log.send("r#{a.id}", 5000)
end

def observer(label: String) -> Void
  puts("observer #{label}")
end

def main() -> Void
  # 1. FIFO of parked senders & ready queue order
  ch: Channel[Int] = Channel.new(1)
  log: Channel[String] = Channel.new()
  _ = ch.send(10, 5000)
  s1 = Task.spawn(&sender, SendArgs(ch: ch, v: 1, log: log))
  s2 = Task.spawn(&sender, SendArgs(ch: ch, v: 2, log: log))
  s3 = Task.spawn(&sender, SendArgs(ch: ch, v: 3, log: log))
  Task.sleep(1)
  puts("recv0: #{ch.recv(5000).unwrap!}")
  obs = Task.spawn(&observer, "after-wake-sender")
  Task.await(s1)
  Task.await(obs)
  puts("recv1: #{ch.recv(5000).unwrap!}")
  Task.await(s2)
  puts("recv2: #{ch.recv(5000).unwrap!}")
  Task.await(s3)
  puts("recv3: #{ch.recv(5000).unwrap!}")
  puts("empty? #{ch.empty?}")

  # 2. FIFO of parked receivers & handoff
  r1 = Task.spawn(&receiver, RecvArgs(ch: ch, id: 1, log: log))
  r2 = Task.spawn(&receiver, RecvArgs(ch: ch, id: 2, log: log))
  r3 = Task.spawn(&receiver, RecvArgs(ch: ch, id: 3, log: log))
  Task.sleep(1)
  _ = ch.send(100, 5000)
  obs2 = Task.spawn(&observer, "after-wake-receiver")
  _ = ch.send(200, 5000)
  _ = ch.send(300, 5000)
  Task.await(r1)
  Task.await(r2)
  Task.await(r3)
  Task.await(obs2)

  # 3. Close with parked senders
  _ = ch.send(1, 5000)
  ps1 = Task.spawn(&sender, SendArgs(ch: ch, v: 11, log: log))
  ps2 = Task.spawn(&sender, SendArgs(ch: ch, v: 12, log: log))
  Task.sleep(1)
  puts("before close: closed?=#{ch.closed?} empty?=#{ch.empty?}")
  ch.close
  puts("after close: closed?=#{ch.closed?} empty?=#{ch.empty?}")
  Task.await(ps1)
  Task.await(ps2)
  puts("drained buffered: #{ch.recv(5000).unwrap!}")
  puts("after drain: closed?=#{ch.closed?} empty?=#{ch.empty?}")
  case ch.recv(5000)
    ok(v) -> puts("unexpected: #{v}")
    error(e) -> puts("closed recv: #{e.kind} #{e.message}")
  end

  # 4. Close with parked receivers and reason
  ch2: Channel[Int] = Channel.new(1)
  pr1 = Task.spawn(&receiver, RecvArgs(ch: ch2, id: 21, log: log))
  pr2 = Task.spawn(&receiver, RecvArgs(ch: ch2, id: 22, log: log))
  Task.sleep(1)
  err_res: Result[Void] = error("boom", kind: "custom.err", code: 42)
  case err_res
    ok(_) -> ch2.close
    error(e) ->
      ch2.close(e)
      ch2.close
  end
  Task.await(pr1)
  Task.await(pr2)
  case ch2.send(99, 5000)
    ok(_) -> puts("unexpected send")
    error(e) -> puts("closed send reason: #{e.kind} #{e.message}")
  end

  # 5. Inspect & unbounded Channel.new/0
  IO.inspect(ch2)
  puts("unbounded empty?=#{log.empty?} closed?=#{log.closed?}")
end
