def worker() -> Int
  puts("X" * System.args()[0].to_i!())
  return 1 / 0
end

def main() -> Void
  _t = Task.spawn(&worker)
  while Task.pending_count() > 0
    Task.sleep(0)
  end
end
