struct Point
  x: Int
  label: Optional[String]
end

enum Reading
  Off
  On(Point, List[Int])
end

host module Board
  def list(x: List[Int]) -> List[Int]
  def ints(x: Map[Int, String]) -> Map[Int, String]
  def texts(x: Map[String, Int]) -> Map[String, Int]
  def maybe(x: Optional[String]) -> Optional[String]
  def result(x: Result[Int]) -> Result[Int]
  def done(x: Result[Void]) -> Result[Void]
  def point(x: Point) -> Point
  def reading(x: Reading) -> Reading
end

def main() -> Void
  p = Point(x: 4, label: some("north"))
  r = Reading.On(p, [1, 2])
  puts(Board.list([1, 2]) == [1, 2])
  puts(Board.ints({1: "one"}) == {1: "one"})
  puts(Board.texts({"a": 2}) == {"a": 2})
  puts(Board.maybe(none) == none)
  puts(Board.maybe(some("a")) == some("a"))
  puts(Board.result(ok(42)).unwrap! == 42)
  puts(Board.done(ok()).ok?)
  puts(Board.point(p) == p)
  puts(Board.reading(r) == r)
  puts(Board.reading(Reading.Off) == Reading.Off)
end
