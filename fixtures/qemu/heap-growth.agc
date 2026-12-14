def main() -> Void
  puts("before")
  items: List[String] = []
  for _ in 0...1024
    items = items.push("x" * 131072)
  end

  puts(items.length())
end
