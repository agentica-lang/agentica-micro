def main() -> Void
  text = "x" * 40000
  data = text.bytes
  puts("before")
  if System.args.size == 0
    puts((data + data).length)
  elsif System.args.size == 1
    puts("#{text}#{text}".bytes.length)
  else
    puts("#{text}#{text}#{text}".bytes.length)
  end
end
