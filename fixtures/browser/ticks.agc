# Prints between sleeps, beside a task that works for longer than a turn, and
# ends with an exit code of its own.
def main() -> Void
  puts("comienzo: ñ, 漢字, 😀")
  total = Task.spawn(&sum, 5000)
  for tick in 1..3
    started = Time.monotonic_ns()
    Task.sleep(20)
    slept = Time.monotonic_ns() - started >= 20000000
    puts("tick #{tick}, slept: #{slept}")
  end
  puts("sum: #{Task.await(total)}")
  System.exit(3)
end

def sum(count: Int) -> Int
  total = 0
  for i in 1..count
    total = total + i
  end
  total
end
