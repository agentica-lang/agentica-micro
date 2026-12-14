host module Board
  resource Counter

  def open() -> Counter
  def wait() -> Void
end

def worker() -> Bool
  _c = Board.open()
  return true
end

def main() -> Void
  t = Task.spawn(&worker)
  Board.wait()
  Task.cancel(t)
  puts("cancelled")
end
