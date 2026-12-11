struct Send
  channel: Channel[Int]
  id: Int
  timeout: Int
end

struct Join
  task: Task[Int]
  id: Int
  timeout: Int
end

def send(args: Send) -> Void
  case args.channel.send(args.id, args.timeout)
    ok(_) -> puts("sent #{args.id}")
    error(e) -> puts("send #{args.id}: #{e.kind}")
  end
end

def join(args: Join) -> Void
  case Task.await(args.task, args.timeout)
    Await.Done(value) -> puts("await #{args.id}: #{value}")
    Await.TimedOut -> puts("await #{args.id}: timed out")
  end
end

def receive(ch: Channel[Int]) -> Int
  ch.recv(1000).unwrap!
end

def main() -> Void
  ch: Channel[Int] = Channel.new(1)
  ch.send(0, 0).unwrap!
  first = Task.spawn(&send, Send(channel: ch, id: 1, timeout: 1000))
  middle = Task.spawn(&send, Send(channel: ch, id: 2, timeout: 10))
  last = Task.spawn(&send, Send(channel: ch, id: 3, timeout: 1000))
  gate: Channel[Int] = Channel.new(1)
  worker = Task.spawn(&receive, gate)
  a = Task.spawn(&join, Join(task: worker, id: 1, timeout: 1000))
  b = Task.spawn(&join, Join(task: worker, id: 2, timeout: 10))
  c = Task.spawn(&join, Join(task: worker, id: 3, timeout: 1000))
  Task.sleep(40)
  puts(ch.recv(0).unwrap!)
  Task.await(first)
  puts(ch.recv(0).unwrap!)
  Task.await(last)
  puts(ch.recv(0).unwrap!)
  Task.await(middle)
  gate.send(42, 0).unwrap!
  Task.await(a)
  Task.await(b)
  Task.await(c)
end
