host module Board
  def echo(x: Int16) -> Int16
end

def main() -> Void
  x: Int16 = -32768
  IO.inspect(Board.echo(x) == x)
end
