struct Reading
  value: Float32
end

host module Board
  def make() -> Float32

  def send(message: Reading) -> Void
end

def main() -> Void
  Board.send(Reading(value: Board.make()))
end
