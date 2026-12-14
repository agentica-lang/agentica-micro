host module Board
  resource Counter

  def create() -> Counter
  def open() -> Counter
  def wait() -> Void
end

def worker() -> Int
  _c = Board.open()
  return 1
end

def main() -> Void
  t = Task.spawn(&worker)
  Board.wait()
  cs = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16].map do |_x|
    Board.create()
  end
  puts(Task.await(t))
  puts(cs.size)
end
