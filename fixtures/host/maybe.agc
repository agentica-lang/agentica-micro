host module Board
  resource Counter

  def maybe() -> Optional[Counter]
end

def main() -> Void
  puts(Board.maybe().some?)
end
