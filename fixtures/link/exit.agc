host module Link
  resource Peer


  def start(args: List[String], room: Int) -> Result[Peer]

  def parent() -> Optional[Peer]

  def send(peer: Peer, message: Int, timeout_ms: Int) -> Result[Void]

  def recv(peer: Peer, timeout_ms: Int) -> Result[Int]
end

def crash() -> Void
  items = [1]
  puts(items[items.length])
end

def hear(peer: Link.Peer) -> Void
  case Link.recv(peer, 1000)
    ok(n) -> puts(n)
    error(e) -> puts("#{e.kind}: #{e.message.split("\n")[0]}")
  end
end

def child(peer: Link.Peer, mode: String) -> Void
  case mode
    "worker" ->
      _ = Task.spawn(&crash)
      Task.sleep(1)
    "exit" -> System.exit(1)
    _ ->
      hear(peer)
      case Link.send(peer, 9223372036854775807, 0)
        ok(_) -> puts("sent")
        error(e) -> puts(e.kind)
      end
  end
end

def main() -> Void
  mode = System.args()[0]
  case Link.parent()
    some(peer) -> child(peer, mode)
    none ->
      case Link.start([mode], 4)
        ok(peer) ->
          Task.sleep(2)
          case mode
            "normal" -> puts("done")
            "crash" -> crash()
            _ ->
              hear(peer)
              case Link.send(peer, 9223372036854775807, 0)
                ok(_) -> puts("sent")
                error(e) -> puts(e.kind)
              end
          end
        error(e) -> puts(e.message)
      end
  end
end
