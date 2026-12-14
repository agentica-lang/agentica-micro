host module Board
  resource Counter

  def create() -> Counter
  def bump(c: Counter, by: Int) -> Int
  def current(c: Counter) -> Int
end

struct Pair
  c: Board.Counter
  n: Int
end

def main() -> Void
  c = Board.create()
  puts(Board.bump(c, 2))
  puts(Board.current(c))
  cs = [Board.create()]
  puts(Board.bump(cs.at(0), 5))
  p = Pair(c: Board.create(), n: 7)
  puts(Board.current(p.c))
  puts(p.n)
end
