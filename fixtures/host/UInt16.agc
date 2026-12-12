host module Board
  def echo(x: UInt16) -> UInt16
end

def main() -> Void
  x: UInt16 = 65535
  IO.inspect(Board.echo(x) == x)
end
