host module Board
  def echo(x: Int8) -> Int8
end

def main() -> Void
  x: Int8 = -128
  IO.inspect(Board.echo(x) == x)
end
