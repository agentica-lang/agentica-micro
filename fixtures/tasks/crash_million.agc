def boom(n: Int) -> Int
  return 42 / n
end

def main() -> Void
  i = 0
  while i < 1000000
    Task.spawn(&boom, 0)
    Task.sleep(0)
    i += 1
  end
  puts(i)
end
