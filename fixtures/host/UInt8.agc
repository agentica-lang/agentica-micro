host module Board
  def echo(x: UInt8) -> UInt8
end

def main() -> Void
  x: UInt8 = 255
  IO.inspect(Board.echo(x) == x)
end
