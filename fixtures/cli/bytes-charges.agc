struct Job
  ch: Channel[Int]
  kind: Int
end

def step(kind: Int, a: Bytes, b: Bytes, c: Bytes, l: List[Int], parts: List[Bytes]) -> Int
  if kind == 0
    return (b == c).to_s.length + (b == b).to_s.length + (a == b).to_s.length
  elsif kind == 1
    return a.index(121, 0).unwrap_or(0)
  elsif kind == 2
    return a.to_i(0, 3000).unwrap_or(1)
  elsif kind == 3
    return String.from_bytes(b).unwrap!.length
  elsif kind == 4
    return a.take(300).to_a.size
  elsif kind == 5
    return Bytes.from_list(l).unwrap!.length
  elsif kind == 6
    return "#{l}".bytes.length
  end
  return Bytes.concat(parts).length
end

def produce(job: Job) -> Int
  ch = job.ch
  kind = job.kind
  a = (("1" * 3007) + "y").bytes
  b = ("x" * 3000).bytes
  c = (("x" * 2999) + "z").bytes
  l = List.repeat(7, 300)
  parts = [b, b, b]
  k = "k" * 640
  j = JSON.parse("{\"#{k}1\": 1, \"#{k}2\": [1, 2], \"#{k}3\": \"#{k}\"}").unwrap!
  i = 0
  while i < 300
    if kind == 8
      _ = ch.send("#{j}".bytes.length, 0)
    else
      _ = ch.send(step(kind, a, b, c, l, parts), 0)
    end
    i += 1
  end
  return i
end

def batches(kind: Int) -> List[Int]
  ch: Channel[Int] = Channel.new()
  producer = Task.spawn(&produce, Job(ch: ch, kind: kind))
  sizes: List[Int] = []
  total = 0
  while total < 300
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
      sizes = sizes.append(n)
      total += n
    end
  end
  _ = Task.await(producer)
  return sizes
end

def main() -> Void
  kind = 0
  while kind < 9
    puts(batches(kind))
    kind += 1
  end
end
