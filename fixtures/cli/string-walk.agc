# Walks a string by index with `length`, `at` and `slice`, which is linear
# only when indexing does not walk the text from the start each time.
def walk(s: String) -> Int
  hits = 0
  i = 0
  while i < s.length
    if s.at(i) == s.slice(i, 1)
      hits += 1
    end
    i += 1
  end
  return hits
end

def main() -> Void
  puts(walk("a" * 200000))
  puts(walk("é" * 40000))
  puts(walk("añ€😀" * 10000))
end
