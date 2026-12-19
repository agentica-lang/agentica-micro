import {Canvas, Event} from "../../boards/android/canvas"

BACKGROUND = 0xFF0E0E14
PANEL = 0xFF1C1C26
WHITE = 0xFFFFFFFF
GREY = 0xFF8E8E9E
ACCENT = 0xFF38BDF8
GREEN = 0xFF4ADE80
HEADER = 64.0
LIMIT = 120000
WAIT = 60000

struct Part
  from: Int
  to: Int
end

enum Message
  Count(Part)
  Found(Int)
end

host module Link
  resource Peer

  def cores() -> Int
  def start(args: List[String], room: Int) -> Result[Peer]
  def parent() -> Optional[Peer]
  def send(peer: Peer, message: Message, timeout_ms: Int) -> Result[Void]
  def recv(peer: Peer, timeout_ms: Int) -> Result[Message]
end

def prime?(n: Int) -> Bool
  return false if n < 2
  d = 2
  while d * d <= n
    return false if n % d == 0
    d += 1
  end
  true
end

def primes(part: Part) -> Int
  total = 0
  for n in part.from...part.to
    if prime?(n)
      total += 1
    end
  end
  total
end

def worker(parent: Link.Peer) -> Void
  case Link.recv(parent, WAIT)
    ok(Message.Count(part)) -> _ = Link.send(parent, Message.Found(primes(part)), WAIT)
    _ -> return
  end
end

def split_work(workers: Int) -> Result[Int]
  return ok(primes(Part(from: 0, to: LIMIT))) if workers <= 1
  size = LIMIT / workers
  peers: List[Link.Peer] = []
  for i in 0...workers
    peer = try Link.start([], 1024)
    peers = peers.push(peer)
    to = (i + 1) * size
    if i + 1 == workers
      to = LIMIT
    end
    try Link.send(peer, Message.Count(Part(from: i * size, to: to)), WAIT)
  end
  total = 0
  for peer in peers
    case try Link.recv(peer, WAIT)
      Message.Found(n) -> total += n
      _ -> return error("expected a count")
    end
  end
  ok(total)
end

def open() -> Void
  lines: List[String] = []
  running = false
  phase = 0.0
  last = Time.monotonic_ms()
  fps = 0
  frames = 0
  since = last
  counts = [1, 2, 4]
  idx = 0
  active: Optional[Task[String]] = none

  while true
    now = Time.monotonic_ms()
    dt = (now - last).clamp(1, 50).to_f / 1000.0
    last = now
    phase += dt * 3.0
    frames += 1
    if now - since >= 500
      fps = (frames * 1000) / (now - since)
      frames = 0
      since = now
    end

    if not running and idx < counts.size
      running = true
      n = counts[idx]
      active = some(Task.spawn(-> {
        started = Time.monotonic_ms()
        res = split_work(n)
        ms = Time.monotonic_ms() - started
        suffix = ""
        if n != 1
          suffix = "s"
        end
        case res
          ok(total) -> "#{n} VM#{suffix}: #{ms} ms (#{total})"
          error(e) -> "#{n} VM#{suffix}: #{e.message}"
        end
      }))
    end

    if running
      case active
        some(task) ->
          if not task.alive?
            lines = lines.push(Task.await(task))
            idx += 1
            running = false
            active = none
          end
        none -> running = false
      end
    end

    w = Canvas.width()
    Canvas.clear(BACKGROUND)
    Canvas.rect(0.0, 0.0, w, HEADER, 0.0, PANEL)
    Canvas.text(16.0, 42.0, 20.0, 0.0, WHITE, "Cores")
    Canvas.text(w - 16.0, 42.0, 14.0, 1.0, GREY, "#{Link.cores()} cores  #{fps} fps")

    cx = w / 2.0 + Math.cos(phase) * (w * 0.32)
    Canvas.rect(24.0, 108.0, w - 48.0, 8.0, 4.0, PANEL)
    Canvas.circle(cx, 112.0, 14.0, ACCENT)

    lines.each_with_index do |line, i|
      Canvas.rect(16.0, 150.0 + i.to_f * 58.0, w - 32.0, 48.0, 10.0, PANEL)
      Canvas.text(32.0, 180.0 + i.to_f * 58.0, 16.0, 0.0, GREEN, line)
    end
    if idx < counts.size
      Canvas.text(16.0, 340.0, 14.0, 0.0, GREY, "Counting primes up to #{LIMIT}...")
    else
      Canvas.text(16.0, 340.0, 14.0, 0.0, GREY, "Tap to run again")
    end

    Canvas.present()
    event = Canvas.event()
    case event
      Event.Back -> return
      Event.Down(_, _, y) -> return if y < HEADER
      Event.Up(_, _, y) ->
        if y >= HEADER and idx >= counts.size
          lines = []
          idx = 0
        end
      _ -> next
    end
  end
end

def child_worker() -> Bool
  case Link.parent()
    some(parent) ->
      worker(parent)
      true
    none -> false
  end
end

def main() -> Void
  if not child_worker()
    open()
  end
end
