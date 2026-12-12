def boom(n: Int) -> Int
  return 42 / n
end

def relay(n: Int) -> Int
  return Task.await(Task.spawn(&boom, n))
end

def consume() -> Void
  puts(Task.await(Task.spawn(&relay, 0)))
end

def main() -> Void
  consume()
  puts("unreachable")
end
