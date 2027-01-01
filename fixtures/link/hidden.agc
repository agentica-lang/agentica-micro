# Two VMs in an app that is hidden for longer than the limit of the next call,
# which starts as the app is back and has all its time.
LIMIT = 1000
WAIT = 60000

host module Link
  resource Peer


  def start(args: List[String], room: Int) -> Result[Peer]
  def parent() -> Optional[Peer]
  def send(peer: Peer, message: Int, timeout_ms: Int) -> Result[Void]
  def recv(peer: Peer, timeout_ms: Int) -> Result[Int]
end

def main() -> Void
  case Link.parent()
    some(parent) -> meet(parent)
    none ->
      peer = Link.start([], 64).unwrap!
      meet(peer)
      _ = Link.recv(peer, WAIT)
      print("over")
  end
end

def meet(peer: Link.Peer) -> Void
  puts("ready")
  away = false
  while !away
    before = Time.monotonic_ms()
    Task.sleep(10)
    away = Time.monotonic_ms() - before >= LIMIT
  end
  # After the other VM waits, which starts as soon as this one.
  sender = Task.spawn(
    -> {
      Task.sleep(20)
      Link.send(peer, 1, LIMIT).unwrap!
    },
  )

  case Link.recv(peer, LIMIT)
    ok(n) -> puts("heard #{n}")
    error(e) -> puts(e.kind)
  end
  Task.await(sender)
end
