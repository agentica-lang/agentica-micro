host module Board
  def echo(x: Int32) -> Int32
end

def main() -> Void
  x: Int32 = -2147483648
  IO.inspect(Board.echo(x) == x)
end
