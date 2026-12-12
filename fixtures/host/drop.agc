host module Board
  resource Counter

  def create() -> Counter
  def bump(c: Counter, by: Int) -> Int
end

def main() -> Void
  c = Board.create()
  puts(Board.bump(c, 3))
  c = Board.create()
  puts(Board.bump(c, 4))
end
