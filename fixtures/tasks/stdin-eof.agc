def reader(label: String) -> Void
  puts("ready #{label}")
  IO.flush()
  case IO.gets()
    ok(line) -> puts("line #{label}: #{line}")
    error(_) -> puts("eof #{label}")
  end
end

def main() -> Void
  first = Task.spawn(&reader, "first")
  second = Task.spawn(&reader, "second")
  Task.await(first)
  Task.await(second)
  late = Task.spawn(&reader, "late")
  Task.await(late)
end
