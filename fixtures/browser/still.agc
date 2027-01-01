# A program whose VMs all write what they do, for `still.py`, which stops them:
# each letter is of one kind of work.
import {Canvas, Event} from "../../boards/android/canvas"

WAIT = 30000
GAP = 1000

host module Link
  resource Peer

  def start(args: List[String], room: Int) -> Result[Peer]
  def parent() -> Optional[Peer]
  def send(peer: Peer, message: String, timeout_ms: Int) -> Result[Void]
  def recv(peer: Peer, timeout_ms: Int) -> Result[String]
end

# More than the room, both ways at once, and each message in its place.
def flood(peer: Link.Peer, letter: String) -> Void
  Task.spawn do
    n = 0
    while true
      Link.send(peer, "#{n} " + "x" * 90, WAIT * 10).unwrap!
      n += 1
    end
  end
  n = 0
  while true
    heard = Link.recv(peer, WAIT * 10).unwrap!
    if heard.split(" ")[0] != "#{n}"
      puts("#{heard} came in place of #{n}")
    end
    n += 1
    if n % 100 == 0
      puts(letter)
    end
  end
end

# Writes the letter when more time went by than between two turns.
def clock(letter: String) -> Void
  last = Time.monotonic_ms()
  while true
    Task.sleep(5)
    now = Time.monotonic_ms()
    if now - last > GAP
      puts(letter)
    end
    last = now
  end
end

def other(parent: Link.Peer, work: String) -> Void
  case work
    "busy" ->
      n = 0
      while true
        n += 1
        if n % 200000 == 0
          puts("b")
        end
      end
    "sleep" ->
      while true
        Task.sleep(5)
        puts("s")
      end
    "recv" ->
      while !Link.recv(parent, 5).ok?
        puts("r")
      end
    "flood" -> flood(parent, "f")
    "clock" -> clock("t")
    _ -> [0][1]
  end
end

def main() -> Void
  case Link.parent()
    some(parent) -> other(parent, System.args()[0])
    none -> first()
  end
end

def first() -> Void
  peers = ["busy", "sleep", "recv"].map do |work| Link.start([work], 100).unwrap! end
  clocks = Link.start(["clock"], 100).unwrap!
  Task.spawn do flood(Link.start(["flood"], 1000).unwrap!, "F") end
  Task.spawn do clock("T") end
  Canvas.clear(0xFF203040)
  Canvas.present()
  while true
    Canvas.wait(WAIT)
    case Canvas.event()
      Event.Text("c") ->
        peer = Link.start(["crash"], 100).unwrap!
        Task.spawn do
          case Link.recv(peer, WAIT)
            ok(_) -> puts("a message")
            error(e) -> puts("C #{e.kind}")
          end
        end
      Event.Text("e") ->
        puts("#{peers.length + [clocks].length} and the end")
        System.exit(5)
      Event.Text(text) -> puts("K#{text}")
      Event.Down(_, _, _) -> puts("D")
      Event.Up(_, x, _) -> puts("U#{x}")
      _ -> Task.sleep(0)
    end
  end
end
