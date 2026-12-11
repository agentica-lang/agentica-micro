def target() -> Int
  n = 0
  while n < 1000
    n += 1
  end
  return n
end

def main() -> Void
  work = Task.spawn(&target)
  first = Task.spawn do
    _value = Task.await(work)
    puts("first")
  end
  second = Task.spawn do
    _value = Task.await(work)
    puts("second")
  end
  IO.inspect(Task.pending_count())
  Task.await(first)
  Task.await(second)
  IO.inspect(Task.pending_count())
end
