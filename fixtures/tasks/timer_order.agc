def worker() -> Int
  Task.sleep(2)
  42
end

def main() -> Void
  while Time.monotonic_ms() % 2 != 0
    Task.sleep(0)
  end

  task = Task.spawn(&worker)
  IO.inspect(Task.await(task, 2))
  puts(Task.await(task))
end
