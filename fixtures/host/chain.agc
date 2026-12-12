host module Board
  def echo(x: Result[Int]) -> Result[Int]
end

def main() -> Void
  r: Result[Int] = error("root", kind: "io", code: 9)
  i = 0
  while i < 10000
    case r
      ok(n) -> puts(n)
      error(e) -> r = error("outer", details: {"a": "b"}, cause: e)
    end
    i = i + 1
  end
  copy = Board.echo(r)
  puts(copy == r)
  case copy
    ok(n) -> puts(n)
    error(e) ->
      puts(e.details)
      case r
        ok(n) -> puts(n)
        error(original) -> puts(e.location == original.location)
      end
      puts(e.message)
  end
end
