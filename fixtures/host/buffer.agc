host module Board
  def sample() -> String
  def echo(x: String) -> String
  def check(x: String) -> Bool
end

def main() -> Void
  IO.inspect(Board.check(Board.echo(Board.sample())))
end
