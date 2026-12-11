def finish() -> Void
end

def main() -> Void
  mode = System.args().at(1)
  ms = System.args().at(2).to_i!
  if mode == "recv"
    ch: Channel[Int] = Channel.new(1)
    _ = ch.recv(ms)
  else
    worker = Task.spawn(&finish)
    Task.await(worker, ms)
  end
end
