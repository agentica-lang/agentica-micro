def sleeper() -> Result[Int]
  Task.sleep(1000)
  return ok(21)
end

def joiner(t: Task[Result[Int]]) -> Result[Int]
  case Task.await(t, 900)
    Await.Done(r) -> return r
    _ -> return ok(22)
  end
end

def reader() -> Result[Int]
  _ = IO.gets()
  return ok(23)
end

def main() -> Void
  ready = Task.spawn(&sleeper)
  Task.cancel(ready)
  puts(Task.await(ready).message())
  target = Task.spawn(&sleeper)
  join = Task.spawn(&joiner, target)
  input = Task.spawn(&reader)
  Task.sleep(0)
  Task.cancel(join)
  Task.cancel(input)
  Task.cancel(target)
  puts(Task.await(join).message())
  puts(Task.await(input).message())
  puts(Task.await(target).message())
  Task.sleep(0)
  puts(Task.pending_count())
end
