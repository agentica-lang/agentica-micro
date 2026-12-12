def worker() -> Result[Int]
  puts("worker ran")
  return ok(42)
end

def main() -> Void
  task = Task.spawn(&worker)
  Task.cancel(task)
  case Task.await(task)
    error(e) -> puts(e.kind)
    _ -> System.exit(2)
  end
  puts(Task.alive?(task))
  puts(Task.pending_count())
end
