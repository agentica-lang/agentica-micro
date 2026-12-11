def follow(inbox: Channel[Task[Void]]) -> Void
  Task.await(inbox.recv(100).unwrap!)
end

def close_cycle(inbox: Channel[Task[Void]]) -> Void
  Task.await(inbox.recv(100).unwrap!)
end

def main() -> Void
  left: Channel[Task[Void]] = Channel.new(1)
  middle: Channel[Task[Void]] = Channel.new(1)
  right: Channel[Task[Void]] = Channel.new(1)
  a = Task.spawn(&follow, left)
  b = Task.spawn(&follow, middle)
  c = Task.spawn(&close_cycle, right)
  left.send(b, 0).unwrap!
  middle.send(c, 0).unwrap!
  right.send(a, 0).unwrap!
  Task.await(a)
end
