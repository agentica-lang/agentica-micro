def main() -> Void
  puts("before")
  case System.args()[0]
    "warn" -> IO.warn("warning")
    "inspect" -> IO.inspect("inspected")
    _ -> System.exit(2)
  end
  puts("after")
end
