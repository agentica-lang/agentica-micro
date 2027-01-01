# The first VM and the others that it starts, each in a Worker.

WAIT = 30000

host module Link
  resource Peer

  def cores() -> Int
  def start(args: List[String], room: Int) -> Result[Peer]
  def parent() -> Optional[Peer]
  def send(peer: Peer, message: String, timeout_ms: Int) -> Result[Void]
  def recv(peer: Peer, timeout_ms: Int) -> Result[String]
  def close(peer: Peer) -> Void
end

host module Canvas
  def width() -> Float
end

def show(r: Result[String]) -> Void
  case r
    ok(text) -> puts(text)
    error(e) -> puts("#{e.kind}: #{e.message.split("\n")[0]}")
  end
end

def tell(peer: Link.Peer, text: String) -> Void
  Link.send(peer, text, WAIT).unwrap!
end

def hear(peer: Link.Peer) -> String = Link.recv(peer, WAIT).unwrap!

# More than the room, both ways at once.
def flood(peer: Link.Peer) -> Void
  sent = Task.spawn do
    for n in 0...300
      tell(peer, "#{n} " + "x" * 90)
    end
  end
  for n in 0...300
    heard = hear(peer)
    if heard.split(" ")[0] != "#{n}"
      puts("#{heard} came in place of #{n}")
    end
  end
  Task.await(sent)
end

def other(parent: Link.Peer, args: List[String]) -> Void
  case args[0]
    "args" -> tell(parent, "#{args}")
    "echo" ->
      tell(parent, hear(parent))
      flood(parent)
      show(Link.recv(parent, WAIT))
      tell(parent, "last words")
    "crash" ->
      puts(args[args.length])
    "canvas" ->
      puts(Canvas.width())
    "start" ->
      case Link.start(["args"], 100)
        ok(_) -> tell(parent, "a grandchild")
        error(e) -> tell(parent, e.message)
      end
    "wait" -> _ = Link.recv(parent, WAIT)
    "busy" ->
      tell(parent, "busy")
      while true
      end
    _ -> return
  end
end

def open(args: List[String]) -> Link.Peer = Link.start(args, 1000).unwrap!

def echo() -> Void
  peer = open(["echo"])
  size = 1000
  while !Link.send(peer, "x" * size, 0).ok?
    size -= 1
  end
  puts("as large as the room: #{size > 900 and hear(peer).length == size}")
  flood(peer)
  puts("heard all")
  Link.close(peer)
  show(Link.recv(peer, WAIT))
  show(Link.recv(peer, WAIT))
end

def many() -> Void
  peers: List[Link.Peer] = []
  while peers.length < 15
    case Link.start(["wait"], 1000)
      ok(peer) -> peers = peers.push(peer)
      # The Worker of one that is over may still be there.
      error(_) -> Task.sleep(1)
    end
  end
  case Link.start(["wait"], 1000)
    ok(_) -> puts("one more than #{peers.length}")
    error(e) -> puts("#{peers.length} and #{e.message}")
  end
end

def main() -> Void
  case Link.parent()
    some(parent) -> other(parent, System.args())
    none ->
      puts(Link.cores() > 0)
      show(Link.recv(open(["args", "two words", "ñ 🦤", ""]), WAIT))
      for mode in ["end", "crash", "canvas", "start"]
        show(Link.recv(open([mode]), WAIT))
      end
      echo()
      many()
      while true
        case Link.start(["busy"], 1000)
          ok(busy) ->
            show(Link.recv(busy, WAIT))
            break
          error(_) -> Task.sleep(1)
        end
      end
      System.exit(7)
  end
end
