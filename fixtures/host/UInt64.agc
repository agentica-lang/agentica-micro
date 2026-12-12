host module Board
  def sample() -> UInt64
  def echo(x: UInt64) -> UInt64
  def check(x: UInt64) -> Bool
end

def main() -> Void
  IO.inspect(Board.check(Board.echo(Board.sample())))
end
