def boom(n: Int) -> Int
  return 42 / n
end

def relay(n: Int) -> Int
  return Task.await(Task.spawn(&boom, n))
end

def main() -> Void
  puts(Task.await(Task.spawn(&relay, 0)))
end
