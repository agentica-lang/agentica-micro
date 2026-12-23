# Small enough to count by hand: a loop, a tail call, a native loop, one
# with no pass, a block and a task that waits.
def double(n: Int) -> Int
  n * 2
end

def down(n: Int) -> Int
  if n == 0
    return 0
  end
  down(n - 1)
end

def waits(ch: Channel[Int]) -> Int
  double(ch.recv(1000).unwrap_or(0))
end

def main() -> Void
  i = 0
  while i < 3
    i = i + 1
  end
  5.times do |n| double(n) end
  0.times do |n| double(n) end
  ch: Channel[Int] = Channel.new(1)
  task = Task.spawn(&waits, ch)
  Task.sleep(1)
  _ = ch.send(21, 1000)
  total = [down(4), Task.await(task)].map(&double).reduce(0) do |acc, n| acc + n end
  puts("#{total}")
end
