module A
  struct Point
    x: Int
  end

  enum Colour
    Red
  end
end

module B
  struct Point
    x: Int
  end

  enum Colour
    Red
  end
end

host module Board
  def point() -> A.Point
  def colour() -> A.Colour
end

def main() -> Void
  puts(Board.point())
  puts(Board.colour())
  puts(B.Point(x: 2))
  puts(B.Colour.Red)
end
