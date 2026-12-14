host module Board
  def read(n: Int) -> Bytes
  def wait() -> Void
  def mark(n: Int) -> Int
end

def worker() -> Bool
  Board.read(2)
  return true
end

def main() -> Void
  t = Task.spawn(&worker)
  Board.wait()
  Task.cancel(t)
  puts(Board.mark(1))
end
