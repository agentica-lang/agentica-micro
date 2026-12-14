host module Board
  resource Counter

  def maybe() -> Optional[Counter]
  def wait() -> Void
end

def worker() -> Bool
  _c = Board.maybe()
  return true
end

def main() -> Void
  t = Task.spawn(&worker)
  Board.wait()
  Task.cancel(t)
  puts("cancelled")
end
