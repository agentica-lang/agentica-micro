enum Big
  A1
  A2
  A3
  A4
  A5
  A6
  A7
  B1
  B2
  B3
  B4
  B5
  B6
  B7
  C1
  C2
  C3
  C4
  C5
  C6
  C7
end

enum Color
  Red
  Green
  Blue2
end

def fail(n: Int) -> Result[Int]
  error("bad #{n}", kind: "db.constraint", code: n)
end

def main() -> Void
  puts(Color.parse("Red"))
  r = Color.parse("Blue")
  puts(r)
  puts(r.ok?)
  puts(r.message)
  puts(Color.Green.name)
  puts(ok().ok?)
  puts(ok(5).message.size)
  results = [1, 2].map do |n|
    fail(n)
  end
  puts(results)
  puts(results.map do |x| x.message end)
  f3 = fail(3)
  puts(f3.unwrap_or(9))
  plain: Result[Int] = error("plain")
  puts(plain.message)
  case fail(5)
    error(e) -> puts(e.location)
    ok(n) -> puts(n)
  end
  case Color.parse("Nope")
    error(e) -> puts("#{e.location} #{e.is_a?("argument")} #{e.is_a?("arg")}")
    ok(c) -> puts(c.name)
  end
  looked = [1, 2].find do |x| x > 5 end
  case looked
    error(missing) -> puts("#{missing.message} at #{missing.location}")
    ok(x) -> puts(x)
  end
  puts(Big.parse("q\"x").message)
  puts(Big.parse("C4").ok?)
  puts(fail(4).unwrap!)
end
