host module Board
  def echo(x: UInt32) -> UInt32
end

def main() -> Void
  x: UInt32 = 4294967295
  IO.inspect(Board.echo(x) == x)
end
