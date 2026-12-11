def main() -> Void
  text = "[" * 100000 + "null" + "]" * 100000
  puts("parsing")
  puts(JSON.parse(text))
end
