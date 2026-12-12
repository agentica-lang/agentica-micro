def warn() -> Int
  args = System.args()
  IO.warn("X" * args[0].to_i!())
  if args[2] == "exit"
    System.exit(42)
  end
  return 1 / 0
end

def main() -> Void
  if System.args()[1] == "main"
    _ = warn()
  else
    _t = Task.spawn(&warn)
    while Task.pending_count() > 0
      Task.sleep(0)
    end
  end
end
