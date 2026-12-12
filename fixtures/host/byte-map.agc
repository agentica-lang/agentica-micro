host module Board
  def sample() -> Map[Bytes, String]
  def echo(x: Map[Bytes, String]) -> Map[Bytes, String]
  def check(x: Map[Bytes, String]) -> Bool
end

def main() -> Void
  puts(Board.check(Board.echo(Board.sample())))
end
