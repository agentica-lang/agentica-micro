def follow(inbox: Channel[Task[Void]]) -> Void
  Task.await(inbox.recv(100).unwrap!)
end

def main() -> Void
  inbox: Channel[Task[Void]] = Channel.new(1)
  child = Task.spawn(&follow, inbox)
  inbox.send(child, 0).unwrap!
  Task.await(child)
end
