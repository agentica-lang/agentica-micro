WAIT = 60000

struct Part
  from: Int
  to: Int
end

enum Message
  Count(Part)
  Found(Int)
end

host module Link
  resource Peer

  def cores() -> Int
  def start(args: List[String], room: Int) -> Result[Peer]
  def parent() -> Optional[Peer]
  def send(peer: Peer, message: Message, timeout_ms: Int) -> Result[Void]
  def recv(peer: Peer, timeout_ms: Int) -> Result[Message]
end

def prime?(n: Int) -> Bool
  return false if n < 2
  d = 2
  while d * d <= n
    return false if n % d == 0
    d += 1
  end
  true
end

def primes(part: Part) -> Int
  total = 0
  for n in part.from...part.to
    if prime?(n)
      total += 1
    end
  end
  total
end

def worker(parent: Link.Peer) -> Result[Void]
  case try Link.recv(parent, WAIT)
    Message.Count(part) -> Link.send(parent, Message.Found(primes(part)), WAIT)
    _ -> error("expected a part")
  end
end

def split(workers: Int, limit: Int) -> Result[Int]
  size = limit / workers
  peers: List[Link.Peer] = []
  for i in 1...workers
    peer = try Link.start([], 1024)
    peers = peers.push(peer)
    try Link.send(peer, Message.Count(Part(from: i * size, to: (i + 1) * size)), WAIT)
  end
  total = primes(Part(from: 0, to: size))
  for peer in peers
    case try Link.recv(peer, WAIT)
      Message.Found(n) -> total += n
      _ -> return error("expected a count")
    end
  end
  ok(total)
end

def main() -> Void
  case Link.parent()
    some(parent) -> Result.unwrap!(worker(parent))
    none ->
      mode = System.args()[0]
      workers = case mode
        "auto" -> Link.cores().clamp(1, 8)
        "1" -> 1
        "2" -> 2
        "8" -> 8
        _ -> 4
      end
      limit = 64000
      if mode == "test"
        limit = 8000
      end
      puts(Result.unwrap!(split(workers, limit)))
  end
end
