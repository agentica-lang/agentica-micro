host module Board
  def sample() -> Float32
  def echo(x: Float32) -> Float32
  def check(x: Float32) -> Bool
end

def main() -> Void
  IO.inspect(Board.check(Board.echo(Board.sample())))
end
