WAIT = 60000

host module Link
  resource Peer

  def start(args: List[String], room: Int) -> Result[Peer]
  def parent() -> Optional[Peer]
  def send(peer: Peer, message: Int, timeout_ms: Int) -> Result[Void]
  def recv(peer: Peer, timeout_ms: Int) -> Result[Int]
end

def grow(text: String) -> String = grow(text + text)

def child(parent: Link.Peer, mode: String) -> Void
  case mode
    "crash" ->
      items = [1]
      puts(items[items.length])
    "heap" -> puts(grow("0123456789").length)
    _ ->
      print("child ")
      puts(mode)
      Result.unwrap!(Link.send(parent, 1, WAIT))
      if mode == "busy"
        while true
        end
      else
        Task.sleep(WAIT)
      end
  end
end

def first(mode: String) -> Void
  if mode == "shutdown"
    busy = Result.unwrap!(Link.start(["busy"], 64))
    asleep = Result.unwrap!(Link.start(["asleep"], 64))
    _ = Result.unwrap!(Link.recv(busy, WAIT))
    _ = Result.unwrap!(Link.recv(asleep, WAIT))
    print("first done")
    System.exit(23)
  else
    peer = Result.unwrap!(Link.start([mode], 1048576))
    case Link.recv(peer, WAIT)
      ok(n) -> puts(n)
      error(e) -> puts(e.kind)
    end
  end
end

def main() -> Void
  mode = System.args()[0]
  case Link.parent()
    some(parent) -> child(parent, mode)
    none -> first(mode)
  end
end
