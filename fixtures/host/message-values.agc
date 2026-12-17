enum Cell
  Empty
  Full(Float)
end

struct Grid
  cells: List[Cell]
  best: List[Optional[Int]]
end

host module Board
  def echo(message: Grid) -> Grid
end

def main() -> Void
  far = Math.exp(1000.0)
  odd = [Cell.Full(far - far), Cell.Full(-0.0), Cell.Full(far)]
  puts(Board.echo(Grid(cells: odd, best: [some(1), none])))
  empty = (0...5000).to_a.map { |_| Cell.Empty }
  none_yet: List[Optional[Int]] = (0...5000).to_a.map { |_| none }
  grid = Grid(cells: empty, best: none_yet)
  puts(Board.echo(grid) == grid)
end
