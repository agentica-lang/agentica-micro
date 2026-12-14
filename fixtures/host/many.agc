host module Board
  resource Counter

  def many() -> List[Counter]
end

def main() -> Void
  cs = Board.many()
  puts(cs.size)
end
