# What the first VM hears of a Worker that ends with no word, and the end of the
# program when one does it only then: `lost-child.js`.

WAIT = 30000

host module Link
  resource Peer

  def start(args: List[String], room: Int) -> Result[Peer]
  def parent() -> Optional[Peer]
  def send(peer: Peer, message: String, timeout_ms: Int) -> Result[Void]
  def recv(peer: Peer, timeout_ms: Int) -> Result[String]
end

def show(r: Result[String]) -> Void
  case r
    ok(text) -> puts(text)
    error(e) -> puts("#{e.kind}: #{e.message}")
  end
end

def main() -> Void
  case Link.parent()
    some(parent) ->
      Link.send(parent, "here", WAIT).unwrap!
      _ = Link.recv(parent, WAIT)
    none ->
      peer = Link.start(["lock"], 100).unwrap!
      show(Link.recv(peer, WAIT))
      Link.send(peer, "end", WAIT).unwrap!
      show(Link.recv(peer, WAIT))
      stays = Link.start(["no lock"], 100).unwrap!
      show(Link.recv(stays, WAIT))
      System.exit(6)
  end
end
