def receive(ch: Channel[Int]) -> Int
  case ch.recv(3600000)
    ok(_) -> 0
    error(e) if e.kind == "channel.closed" -> 1
    error(_) -> 0
  end
end

def main() -> Void
  ch: Channel[Int] = Channel.new(1)
  tasks: List[Task[Int]] = []
  i = 0
  while i < 4096
    tasks = tasks.push(Task.spawn(&receive, ch))
    i += 1
  end

  Task.sleep(0)
  ch.close
  sum = 0
  for task in tasks
    sum += Task.await(task)
  end

  Task.sleep(3600005)
  puts(sum)
end
