host module Board
  resource Counter

  def create() -> Counter
  def current(c: Counter) -> Int
end

def main() -> Void
  puts(Board.current(Board.create()))
end
