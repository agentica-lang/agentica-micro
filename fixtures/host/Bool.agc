host module Board
  def echo(x: Bool) -> Bool
end

def main() -> Void
  x: Bool = true
  IO.inspect(Board.echo(x) == x)
end
