host module Board
  resource Counter

  def create() -> Counter
end

def main() -> Void
  counters = [1, 2].map do |x|
    if x == 2
      System.exit(0)
    end
    Board.create()
  end
  puts(counters.size)
end
