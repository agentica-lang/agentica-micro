def worker(gate: Channel[Int]) -> Int
  _ = gate.recv(3600000)
  return 42 / 0
end

def main() -> Void
  n = System.args()[0].to_i!()
  gate: Channel[Int] = Channel.new()
  i = 0
  while i < n
    _ = Task.spawn(&worker, gate)
    i += 1
  end
  gate.close()
  while Task.pending_count() > 0
    Task.sleep(0)
  end
  puts(n)
end
