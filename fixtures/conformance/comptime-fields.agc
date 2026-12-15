# comptime for: the body runs once per field of a struct, in declaration order, with field.name and value[field];
# comptime if keeps the branch that holds for each field.

struct User
  name: String
  age: Int
  admin: Bool
end

struct Box[T]
  label: String
  value: T
end

def row(user: User) -> List[String]
  cells: List[String] = []
  comptime for field in User.members
    cells = cells.push("#{field.name}=#{user[field]}")
  end

  cells
end

def kinds(user: User) -> String
  out = ""
  comptime for field in User.members
    comptime if field.type == Int
      out += "#{field.name}+1=#{user[field] + 1} "
    elsif field.type == Bool and !(field.name != "admin")
      out += "#{field.name}?#{user[field]} "
    else
      out += "#{field.name}:#{user[field].size} "
    end
  end

  out.strip
end

def describe(box: Box[Int]) -> String
  parts: List[String] = []
  comptime for field in Box.members
    shown = [box].map do |b| b[field].to_s end
    parts = parts.push("#{field.name}:#{shown[0]}")
  end

  parts.join(",")
end

def main() -> Void
  user = User(name: "Ana", age: 30, admin: true)
  puts(row(user).join(" "))
  puts(kinds(user))
  puts(describe(Box(label: "n", value: 7)))
  total = 0
  for n in [1, 2]
    comptime for f in User.members
      comptime for g in Box.members
        total += 1
        if n == 1
          puts("#{f.name} #{g.name}")
        end
      end
    end
  end

  puts(total)
end
