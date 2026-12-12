def main() -> Void
  puts("X" * 100)
  IO.warn("Y" * 100)
  puts("Z" * 100)
  case System.args()[0]
    "exit" -> System.exit(42)
    "crash" -> puts(1 / 0)
    _ -> return
  end
end
