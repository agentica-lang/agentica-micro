def boom(n: Int) -> Result[Int]
  Task.sleep(1)
  return ok(42 / n)
end

def main() -> Void
  task = Task.spawn(&boom, 0)
  case Task.await(task, 1000)
    Await.Done(error(e)) -> puts(e.kind)
    _ -> System.exit(2)
  end
end
