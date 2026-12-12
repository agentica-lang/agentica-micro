host module Board
  def echo(x: Float) -> Float
end

def main() -> Void
  x: Float = -1.25
  IO.inspect(Board.echo(x) == x)
end
