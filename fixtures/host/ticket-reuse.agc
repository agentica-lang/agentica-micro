host module Board
  def read(n: Int) -> Int
  def wait() -> Void
end

def worker() -> Int
  return Board.read(1)
end

def main() -> Void
  t = Task.spawn(&worker)
  Board.wait()
  Task.cancel(t)
  puts(Board.read(1))
end
