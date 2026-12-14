host module Board
  resource Counter

  def create() -> Counter
  def open() -> Counter
  def wait() -> Void
  def bump(c: Counter, by: Int) -> Int
end

def worker() -> Int
  c = Board.open()
  return Board.bump(c, 1)
end

def main() -> Void
  c = Board.create()
  t = Task.spawn(&worker)
  Board.wait()
  Task.cancel(t)
  puts(Board.bump(c, 2))
end
