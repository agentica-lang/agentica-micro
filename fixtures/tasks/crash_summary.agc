def boom(n: Int) -> Result[Int]
  puts("worker before crash")
  return ok(42 / n)
end

def main() -> Void
  puts("main before crash")
  _dropped = Task.spawn(&boom, 0)
  observed = Task.spawn(&boom, 0)
  case Task.await(observed)
    error(e) -> puts(e.kind)
    _ -> System.exit(2)
  end
  puts(Task.pending_count())
  if System.args().size() > 0
    _ = IO.gets()
  end
end
