struct Prod
  ch: Channel[Int]
  n: Int
end

def producer(p: Prod) -> Void
  i = 0
  while i < p.n
    _ = p.ch.send(i, 5000)
    i += 1
  end
  p.ch.close
end

def main() -> Void
  ch: Channel[Int] = Channel.new(16)
  p = Task.spawn(&producer, Prod(ch: ch, n: 1000000))
  sum = 0
  while true
    case ch.recv(5000)
      ok(v) -> sum += v
      error(_) -> break
    end
  end
  Task.await(p)
  puts(sum)
end
