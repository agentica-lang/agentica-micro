struct Point
  x: Float
  name: String
end

enum Shape
  Dot
  Line(Point, Point)
end

enum Message
  Every(Map[String, List[Shape]], Optional[Int], Optional[Int], Map[Int, Bytes], Int8, Bool)
  Results(Result[Int], Result[Void], Result[Point])
end

host module Board
  def echo(message: Message) -> Message
end

def main() -> Void
  a = Point(x: -0.5, name: "ñandú 🦤")
  every = Message.Every(
    {"z": [Shape.Line(a, a), Shape.Dot], "a": [], "many": (0...33).to_a.map { |_| Shape.Dot }},
    none,
    some(-9223372036854775807 - 1),
    {-1: "x\n".bytes, 64: "".bytes},
    -128,
    true
  )
  results = Message.Results(ok(9223372036854775807), ok(), error("lost"))
  puts(Board.echo(every) == every)
  puts(Board.echo(results) == results)
end
