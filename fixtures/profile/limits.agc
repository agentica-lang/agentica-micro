# More stacks, and deeper ones, than the profile keeps.
def left(depth: Int) -> Int
  if depth == 0
    return 1
  end
  left(depth - 1) + right(depth - 1)
end

def right(depth: Int) -> Int
  if depth == 0
    return 1
  end
  left(depth - 1) + right(depth - 1)
end

def deep(n: Int) -> Int
  if n == 0
    return 0
  end
  1 + deep(n - 1)
end

def main() -> Void
  puts("#{deep(600)} #{left(13)}")
end
