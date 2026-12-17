host module Board
  resource Counter

  def make() -> Counter

  def send(message: Map[Int, List[Counter]]) -> Void
end

def main() -> Void
  Board.send({1: [Board.make()]})
end
