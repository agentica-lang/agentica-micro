# The checker lets a resource into a message; the VM does not.

enum Message
  Held(Link.Peer)
end

host module Link
  resource Peer


  def start(args: List[String], room: Int) -> Result[Peer]

  def send(peer: Peer, message: Message, timeout_ms: Int) -> Result[Void]
end

def main() -> Void
  case Link.start([], 100)
    ok(peer) -> _ = Link.send(peer, Message.Held(peer), 0)
    error(e) -> puts(e.message)
  end
end
