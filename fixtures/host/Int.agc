host module Board
  def echo(x: Int) -> Int
end

def main() -> Void
  x: Int = -700
  IO.inspect(Board.echo(x) == x)
end
