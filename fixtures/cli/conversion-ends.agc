def show_error[T](result: Result[T]) -> Void
  case result
    ok(_) -> return
    error(e) -> puts("#{e.kind} #{e.message} #{e.location}")
  end
end

def main() -> Void
  for text in ["-0", "-0.0", "1e+3", "+inf.0", "-inf.0", "+nan.0", "1e9999", "-1e-9999", "2.4703282292062328e-324"]
    puts(text.to_f)
  end

  for text in ["1_0.5", ".5", "5.", "nan", "-nan.0", "1e+", "1\""]
    show_error(text.to_f)
  end

  for range in [1..4, 1...4, 4..1, 1...1, (-9223372036854775808)..9223372036854775807]
    first = range.first
    last = range.last
    puts([first, last])
    show_error(first)
    show_error(last)
  end

  absent: Optional[String] = none
  puts([some(some("a")) == some(absent), some(some("a")) == some(some("b")), some(absent) == some(absent)])
  puts([some("é".bytes) == some("é".bytes), some("é".bytes) == some("à".bytes)])
  puts("é".bytes)
  IO.inspect([some("abcdefghijklmnopqrstuvwxyz0123456789".bytes), some("".bytes)])
  puts((2...2).last.unwrap!)
end
