# T.build: decode[T] builds any struct from a Map[String, String], one copy of the block per field, and stops at the
# first field that does not parse. tests/fixtures/comptime-build-peer.py prints the same lines.

struct User
  name: String
  age: Int
  admin: Bool
end

struct Point
  x: Int
  y: Int
end

struct Triple
  a: Int
  b: Int
  c: Int
end

def decode[T](row: Map[String, String]) -> Result[T]
  T.build do |field|
    text = row.get(field.name, "")
    comptime if field.type == Int
      text.to_i
    elsif field.type == Bool
      text == "true"
    else
      text
    end
  end
end

def show_user(row: Map[String, String]) -> String
  found: Result[User] = decode(row)
  case found
    ok(user) -> "user #{user.name} #{user.age} #{user.admin}"
    error(_) -> "error"
  end
end

def show_point(row: Map[String, String]) -> String
  found: Result[Point] = decode(row)
  case found
    ok(point) -> "point #{point.x + point.y}"
    error(_) -> "error"
  end
end

# Each copy says which field it reads, so a failure on a middle field shows that the later copies never run.
def traced(row: Map[String, String]) -> String
  found = Triple.build do |field|
    puts("read #{field.name}")
    row.get(field.name, "").to_i
  end

  case found
    ok(triple) -> "triple #{triple.a + triple.b + triple.c}"
    error(_) -> "error"
  end
end

def main() -> Void
  puts(show_user({"name": "Ana", "age": "41", "admin": "true"}))
  puts(show_user({"name": "Bo", "age": "7"}))
  puts(show_point({"x": "2", "y": "40"}))
  puts(show_point({"x": "2", "y": "z"}))
  puts(show_point({"x": "q", "y": "z"}))
  puts(traced({"a": "1", "b": "2", "c": "3"}))
  puts(traced({"a": "1", "b": "x", "c": "3"}))
end
