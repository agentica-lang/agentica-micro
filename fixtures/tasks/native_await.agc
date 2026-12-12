def worker(ch: Channel[Int]) -> Int
  return ch.recv(60000).unwrap!
end

def main() -> Void
  ch: Channel[Int] = Channel.new()
  t = Task.spawn(&worker, ch)
  values = [1, 2, 3].map do |x|
    if x == 2
      ch.send(42, 0).unwrap!
    end
    case Task.await(t, [5, 60000, 60000][x - 1])
      Await.Done(n) -> n + x
      _ -> -x
    end
  end
  puts(values.inspect)
end
