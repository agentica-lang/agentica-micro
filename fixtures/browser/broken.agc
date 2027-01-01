# What the other VM hears when one is lost: `broken-child.js` and
# `broken-page.js` break the two.

WAIT = 30000

host module Link
  resource Peer

  def start(args: List[String], room: Int) -> Result[Peer]
  def parent() -> Optional[Peer]
  def send(peer: Peer, message: String, timeout_ms: Int) -> Result[Void]
  def recv(peer: Peer, timeout_ms: Int) -> Result[String]
end

def show(name: String, r: Result[String]) -> Void
  case r
    ok(text) -> puts("#{name}: #{text.length}")
    error(e) -> puts("#{name}: #{e.kind}: #{e.message}")
  end
end

def main() -> Void
  case Link.parent()
    some(parent) ->
      if System.args()[0] == "fails"
        Link.send(parent, "x" * 1000000, WAIT).unwrap!
      end
      show("child", Link.recv(parent, WAIT))
    none ->
      fails = Link.start(["fails"], 1000100).unwrap!
      show("parent", Link.recv(fails, WAIT))
      show("parent", Link.recv(fails, WAIT))
      hears = Link.start(["hears"], 100).unwrap!
      Link.send(hears, "lost", WAIT).unwrap!
      puts("not here")
  end
end
