host module Board
  def read(n: Int) -> Bytes
end

def worker(n: Int) -> Int
  return Board.read(n).size
end

def main() -> Void
  t = Task.spawn(&worker, 1)
  puts(Task.await(t))
end
