# Templates: a generic function with comptime forms runs as one instance per list of types that its calls bind.

struct User
  name: String
  age: Int
end

struct Box[T]
  label: String
  value: T
end

def cells[T](value: T) -> List[String]
  out: List[String] = []
  comptime for field in T.members
    comptime if field.type == Int
      out = out.push("#{field.name}+1=#{value[field] + 1}")
    else
      out = out.push("#{field.name}=#{value[field]}")
    end
  end

  out
end

def row[T](value: T) -> String = cells(value).join(" ")

def count[T, U](value: T, probe: U) -> Int
  found = 0
  comptime for field in T.members
    comptime if field.type == U
      found += 1
    end
  end

  found
end

def main() -> Void
  user = User(name: "Ana", age: 30)
  puts(row(user))
  puts(row(Box(label: "n", value: 7)))
  puts(row(Box(label: "s", value: "t")))
  show: Fn[User, List[String]] = &cells
  puts(show.call(User(name: "Bo", age: 1)).join(","))
  puts(count(user, "x"))
  puts(count(Box(label: "a", value: 1), 2))
end
