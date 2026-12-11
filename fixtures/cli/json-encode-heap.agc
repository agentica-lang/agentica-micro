def main() -> Void
  text = String.from_code(1) * 200000
  puts("encoding")
  puts(JSON.encode(text).length)
end
