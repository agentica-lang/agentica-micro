# A timeout below 1 ms that is not a literal (a literal is CHECK-INVALID-DURATION) halts at the argument.
def one(n: Int) -> Int
  return n
end

def wait(task: Task[Int], ms: Int) -> Result[Int]
  case Task.await(task, ms)
    Await.Done(n) -> return ok(n)
    Await.TimedOut -> return error("timed out")
  end
end

def zero(task: Task[Int]) -> Result[Int]
  return wait(task, 0)
end

def negative(task: Task[Int]) -> Result[Int]
  return wait(task, -1)
end

def main() -> Void
  task = Task.spawn(&one, 1)
  puts(Task.await(task))
  IO.inspect(Task.await(Task.spawn(&zero, task)))
  IO.inspect(Task.await(Task.spawn(&negative, task)))
  ms = 0
  Task.await(task, ms)
  puts("not reached")
end
