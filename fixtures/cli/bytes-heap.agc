def main() -> Void
  text = "x" * 40000
  data = text.bytes
  puts("before")
  if System.args.size > 0
    puts("#{text}#{text}".bytes.length)
  else
    puts((data + data).length)
  end
end
