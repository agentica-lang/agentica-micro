host module Board
  def echo(x: String) -> String
end

def main() -> Void
  x: String = "λ🍎"
  IO.inspect(Board.echo(x) == x)
end
