# What the first VM hears of a Worker that cannot tell its failure:
# `mute-child.js`, or no `child.js` at all.

WAIT = 30000

host module Link
  resource Peer

  def start(args: List[String], room: Int) -> Result[Peer]
  def parent() -> Optional[Peer]
  def send(peer: Peer, message: String, timeout_ms: Int) -> Result[Void]
  def recv(peer: Peer, timeout_ms: Int) -> Result[String]
end

def main() -> Void
  case Link.parent()
    some(parent) ->
      while Link.recv(parent, WAIT).ok?
      end
    none ->
      for _ in 0...2
        peer = Link.start([], 1000).unwrap!
        for n in 0...50
          _ = Link.send(peer, "#{n}", 0)
        end
        case Link.recv(peer, WAIT)
          ok(_) -> puts("a message")
          error(e) -> puts("#{e.kind}: #{e.message}")
        end
      end
      # Another error of the first Workers would show by now.
      Task.sleep(50)
      System.exit(4)
  end
end
