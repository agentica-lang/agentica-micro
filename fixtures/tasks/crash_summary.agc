def boom(n: Int) -> Result[Int]
  return ok(42 / n)
end

def main() -> Void
  _dropped = Task.spawn(&boom, 0)
  observed = Task.spawn(&boom, 0)
  case Task.await(observed)
    error(e) -> puts(e.kind)
    _ -> System.exit(2)
  end
  puts(Task.pending_count())
end
