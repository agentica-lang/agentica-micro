def boom(n: Int) -> Result[Int]
  return ok(42 / n)
end

def get() -> Int
  return Task.await(Task.spawn(&boom, 0)).unwrap! + 1
end

def main() -> Void
  puts(get())
end
