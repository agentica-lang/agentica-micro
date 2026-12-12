def worker() -> Int
  puts("before")
  IO.flush()
  return 1 / 0
end

def main() -> Void
  _t = Task.spawn(&worker)
  while Task.pending_count() > 0
    Task.sleep(0)
  end
end
