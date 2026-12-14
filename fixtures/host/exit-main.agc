host module Board
  resource Counter

  def open() -> Counter
  def wait() -> Void
end

def worker() -> Void
  Board.wait()
  System.exit(0)
end

def main() -> Void
  _ = Task.spawn(&worker)
  _c = Board.open()
  puts("unreachable")
end
