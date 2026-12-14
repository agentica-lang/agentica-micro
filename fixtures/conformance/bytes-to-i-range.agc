def main() -> Void
  data = "123".bytes
  puts(data.to_i(1, 2).unwrap!)
  puts(data.to_i(2, 2).unwrap!)
end
