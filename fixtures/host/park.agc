host module Board
  def read(n: Int) -> Bytes
  def total(b: Bytes) -> Int
end

def worker(n: Int) -> Int
  return Board.total(Board.read(n))
end

def main() -> Void
  t = Task.spawn(&worker, 3)
  puts("spawned")
  puts(Task.await(t))
end
