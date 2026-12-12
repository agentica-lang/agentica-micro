host module Board
  def echo(x: List[Int]) -> List[Int]
end

def main() -> Void
  items = List.repeat(7, 512)
  puts(Board.echo(items) == items)
end
