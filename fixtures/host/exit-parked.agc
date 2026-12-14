host module Board
  resource Counter

  def create() -> Counter
  def current(c: Counter) -> Int
  def read(n: Int) -> Bytes
end

def quitter() -> Void
  System.exit(0)
end

def main() -> Void
  c = Board.create()
  _ = Task.spawn(&quitter)
  puts(Board.read(4).size)
  puts(Board.current(c))
end
