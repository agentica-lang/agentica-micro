# What `Link` refuses, and a VM that lets its peer go.

struct Message
  parts: List[Message]
end

host module Link
  resource Peer


  def cores() -> Int

  def start(args: List[String], room: Int) -> Result[Peer]

  def parent() -> Optional[Peer]

  def send(peer: Peer, message: Message, timeout_ms: Int) -> Result[Void]

  def recv(peer: Peer, timeout_ms: Int) -> Result[Message]
end

def show(r: Result[Message]) -> Void
  case r
    ok(m) -> puts(m)
    error(e) -> puts("#{e.kind}: #{e.message}")
  end
end

def refused(room: Int) -> Void
  case Link.start([], room)
    ok(_) -> puts("started with #{room}")
    error(e) -> puts("#{room}: #{e.message}")
  end
end

# 2^40 values once it is flat.
def send_shared(peer: Link.Peer) -> Void
  tree = Message(parts: [])
  for _ in 0...40
    tree = Message(parts: [tree, tree])
  end
  case Link.send(peer, tree, 1000)
    ok(_) -> puts("sent")
    error(e) -> puts(e.kind)
  end
end

def use_one(room: Int) -> Void
  case Link.start([], room)
    ok(peer) ->
      send_shared(peer)
      show(Link.recv(peer, -1))
      _ = Link.send(peer, Message(parts: []), 0)
    error(e) -> puts(e.message)
  end
end

def main() -> Void
  case Link.parent()
    some(parent) ->
      show(Link.recv(parent, 1000))
      show(Link.recv(parent, 1000))
    none ->
      puts(Link.cores())
      for room in [-1, 0, 16777217]
        refused(room)
      end
      use_one(16777216)
      # Its peer is gone: the other VM hears it while this one still runs.
      Task.sleep(5000)
      refused(1)
  end
end
