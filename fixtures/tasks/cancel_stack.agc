def worker() -> Int
  return 42
end

def consume(task: Task[Int]) -> Int
  return 1 + Task.await(task)
end

def main() -> Void
  task = Task.spawn(&worker)
  Task.cancel(task)
  puts(consume(task))
end
