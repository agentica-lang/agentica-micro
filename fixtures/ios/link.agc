# `Link` in the app. First what the VMs say to each other, and then a frame for
# each answer of a child that computes, beside one that sleeps and one that
# waits. It ends when the phone turns, with the children in the middle of that.
import {Canvas, Event} from "../../boards/android/canvas"

WAIT = 60000
ROOM = 64

host module Link
  resource Peer


  def start(args: List[String], room: Int) -> Result[Peer]
  def parent() -> Optional[Peer]
  def send(peer: Peer, message: Int, timeout_ms: Int) -> Result[Void]
  def recv(peer: Peer, timeout_ms: Int) -> Result[Int]
  def close(peer: Peer) -> Void
end

def main() -> Void
  case Link.parent()
    some(parent) -> child(parent, System.args()[0])
    none ->
      echo()
      puts("nobody reads: #{full()}")
      for role in ["crashes", "crashes unseen", "fills", "draws", "starts"]
        puts("one that #{role}: #{last(role)}")
      end
      many()
      draw()
  end
end

def child(parent: Link.Peer, role: String) -> Void
  case role
    "echoes" ->
      while true
        case Link.recv(parent, WAIT)
          ok(n) -> Link.send(parent, n, WAIT).unwrap!
          error(_) -> return
        end
      end
    "crashes" ->
      items = [1]
      puts(items[items.length])
    "crashes unseen" ->
      items = [1]
      _ = Task.spawn(-> { items[items.length] })
      Task.sleep(1)
    "fills" ->
      texts = ["a", "b"].map do |letter| letter * 200000000 end
      puts(texts.length)
    "draws" -> Canvas.clear(0)
    "starts" -> ready(["sleeps", "listens", "spins"])
    "computes" -> compute(parent)
    "says" ->
      while true
        puts("shown")
        # No line of another VM comes in between.
        print("a child ")
        Task.sleep(50)
        puts("goes on")
      end
    _ ->
      Link.send(parent, 1, WAIT).unwrap!
      case role
        "listens" -> _ = Link.recv(parent, WAIT)
        "sleeps" -> Task.sleep(WAIT)
        _ ->
          while true
          end
      end
  end
end

def compute(parent: Link.Peer) -> Void
  round = 0
  while true
    round += 1
    sum = 0
    for i in 0..20000
      sum += i
    end
    return if !Link.send(parent, sum + round, WAIT).ok?
  end
end

# The place of a VM is free once its thread has ended, which takes a moment, and
# nobody holds its peer.
def launch(role: String) -> Link.Peer
  until = Time.monotonic_ms() + WAIT
  while Time.monotonic_ms() < until
    case Link.start([role], ROOM)
      ok(peer) -> return peer
      error(_) -> Task.sleep(1)
    end
  end
  Link.start([role], ROOM).unwrap!
end

# Each one runs and has said so.
def ready(roles: List[String]) -> List[Link.Peer]
  peers = roles.map do |role| launch(role) end
  for peer in peers
    Link.recv(peer, WAIT).unwrap!
  end
  peers
end

def echo() -> Void
  peer = launch("echoes")
  sender = Task.spawn(
    -> {
      for i in 0...200
        Link.send(peer, i, WAIT).unwrap!
      end
    },
  )

  answers = (0...200).map do |_| Link.recv(peer, WAIT).unwrap! end
  Task.await(sender)
  puts("both ways in order: #{answers == (0...200).to_a}")
  puts("nothing comes: #{kind(Link.recv(peer, 20))}")
  Link.close(peer)
  puts("it ends: #{kind(Link.recv(peer, WAIT))}")
end

def last(role: String) -> String
  peer = launch(role)
  kind(Link.recv(peer, WAIT))
end

def kind(answer: Result[Int]) -> String
  case answer
    ok(n) -> "#{n}"
    error(e) -> e.kind
  end
end

def full() -> String
  peer = launch("computes")
  while true
    case Link.send(peer, 1, 20)
      ok(_) -> next
      error(e) -> return e.kind
    end
  end
  ""
end

# The children of the one that ended are gone, or their places are not free.
def many() -> Void
  peers = ready((0...15).map do |_| "listens" end)
  case Link.start(["listens"], ROOM)
    ok(_) -> puts("one more than 16 VMs")
    error(e) -> puts("with #{peers.length} children: #{e.message}")
  end
end

def draw() -> Void
  worker = launch("computes")
  others = ["says", "listens"].map do |role| launch(role) end
  round = 0
  while Canvas.event() != Event.Resize
    round += 1
    color = 0xFFF05050
    if Link.recv(worker, WAIT).unwrap! == 200010000 + round
      color = 0xFF50F050
    end
    Canvas.clear(0xFF203040)
    Canvas.rect(100.0, 300.0, 200.0, 200.0, 0.0, color)
    Canvas.present()
    puts("shown")
  end
  puts("over with #{others.length + 1} children")
  Task.sleep(50)
end
