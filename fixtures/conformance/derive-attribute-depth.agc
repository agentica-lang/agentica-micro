## A generic function that reads a field named like a derivation of a struct with no type parameters stays an
## ordinary generic function: its recursion on a growing type is no template expansion.

@Derive(key)
struct Id
  n: Int
end

struct Entry[T]
  key: String
  value: T
end

def depth[T](entry: Entry[T], n: Int) -> Int
  return entry.key.size if n == 0

  depth(Entry(key: entry.key, value: [entry.value]), n - 1)
end

def main() -> Void
  puts(depth(Entry(key: "abc", value: 1), 40))
  puts(Id(n: 7).key)
end
