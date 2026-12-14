def produce(ch: Channel[Int]) -> Int
  data = ("x" * 4096).bytes
  i = 0
  while i < 400
    joined = data + data.slice(1, 2000) + data.take(3000)
    _ = ch.send(joined.length + data.index(255, 0).unwrap_or(0), 0)
    i += 1
  end
  return i
end

def main() -> Void
  ch: Channel[Int] = Channel.new()
  producer = Task.spawn(&produce, ch)
  batches: List[Int] = []
  total = 0
  while total < 400
    n = 0
    taking = true
    while taking
      if ch.recv(0).ok?
        n += 1
      else
        taking = false
      end
    end
    if n > 0
      batches = batches.append(n)
      total += n
    end
  end
  puts(batches)
  puts(Task.await(producer))
end
