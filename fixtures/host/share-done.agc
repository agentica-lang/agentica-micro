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

def hold() -> Int
  c = Board.create()
  Board.wait()
  return Board.bump(c, 2)
end

def main() -> Void
  t = Task.spawn(&worker)
  puts(hold())
  puts(Task.await(t))
end
