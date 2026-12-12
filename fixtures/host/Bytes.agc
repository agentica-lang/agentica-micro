host module Board
  def sample() -> Bytes
  def echo(x: Bytes) -> Bytes
  def check(x: Bytes) -> Bool
end

def main() -> Void
  IO.inspect(Board.check(Board.echo(Board.sample())))
end
