# The first VM and one other, in steps that the test runs on one thread.

struct Point
  x: Float
  y: Float
  name: String
end

enum Shape
  Dot
  Line(Point, Point)
end

enum Message
  Every(Map[String, List[Shape]], Optional[Int], Optional[Int], Map[Int, Bytes], Int8, Bool)
  Results(Result[Int], Result[Void], Result[Point])
  Num(Int)
  Text(String)
end

host module Link
  resource Peer


  def start(args: List[String], room: Int) -> Result[Peer]

  def parent() -> Optional[Peer]

  def send(peer: Peer, message: Message, timeout_ms: Int) -> Result[Void]

  def recv(peer: Peer, timeout_ms: Int) -> Result[Message]

  def close(peer: Peer) -> Void
end

def every() -> Message
  a = Point(x: -0.5, y: 1.25, name: "ñandú 🦤")
  b = Point(x: 1.0e300, y: 0.0, name: "")
  many = (0...33).to_a.map { |_| Shape.Dot }
  Message.Every(
    {"z": [Shape.Line(a, b), Shape.Dot], "a": [], "many": many},
    none,
    some(-9223372036854775807 - 1),
    {-1: "x\n".bytes, 64: "".bytes},
    -128,
    true,
  )
end

def results() -> Message = Message.Results(ok(9223372036854775807), ok(), error("lost"))

def show(r: Result[Message]) -> Void
  case r
    ok(m) -> puts(m)
    error(e) -> puts("#{e.kind}: #{e.message.split("\n")[0]}")
  end
end

def show_sent(r: Result[Void]) -> Void
  case r
    ok(_) -> puts("sent")
    error(e) -> puts("#{e.kind}: #{e.message}")
  end
end

def echo(parent: Link.Peer) -> Void
  for _ in 0...2
    case Link.recv(parent, 1000)
      ok(m) -> show_sent(Link.send(parent, m, 0))
      error(e) -> puts(e.message)
    end
  end
end

def other(parent: Link.Peer) -> Void
  puts(System.args())
  echo(parent)
  # Two messages at once, for two calls that wait.
  Task.sleep(100)
  _ = Link.send(parent, Message.Num(1), 0)
  _ = Link.send(parent, Message.Num(2), 0)
  # More than the room: this one waits until the first VM takes some.
  Task.sleep(100)
  sent = 0
  while Link.send(parent, Message.Text("x" * 100), 0).ok?
    sent += 1
  end
  puts("full after #{sent}")
  show_sent(Link.send(parent, Message.Num(sent), 1000))
  # Until the first VM closes its side.
  while Link.recv(parent, 1000).ok?
    puts("a number")
  end
  show(Link.recv(parent, 1000))
  show_sent(Link.send(parent, Message.Text("still heard"), 0))
  puts([1][sent])
end

def second(peer: Link.Peer) -> Result[Message] = Link.recv(peer, 1000)

def first(peer: Link.Peer) -> Result[Void]
  show(Link.recv(peer, 5))
  for m in [every(), results()]
    try Link.send(peer, m, 0)
    back = try Link.recv(peer, 1000)
    puts(back == m)
    puts(back)
  end
  # Both calls end in one turn of the loop. The first task to run cancels the
  # other, whose message goes back for the next call.
  late: Channel[Task[Result[Message]]] = Channel.new(1)
  _early = Task.spawn do
    before = Time.monotonic_ms()
    show(Link.recv(peer, 1000))
    puts(Time.monotonic_ms() - before < 200)
    case late.recv(1000)
      ok(task) -> Task.cancel(task)
      error(_) -> puts("no task")
    end
    show(Link.recv(peer, 0))
  end

  _ = late.send(Task.spawn(&second, peer), 0)
  Task.sleep(400)
  show_sent(Link.send(peer, Message.Text("x" * 3000), 0))
  while true
    case try Link.recv(peer, 1000)
      Message.Num(n) ->
        puts("#{n} came before")
        break
      _ -> Task.sleep(1)
    end
  end
  try Link.send(peer, Message.Num(7), 0)
  Link.close(peer)
  show_sent(Link.send(peer, Message.Text("x" * 3000), 0))
  show(Link.recv(peer, 1000))
  show(Link.recv(peer, 1000))
  show(Link.recv(peer, 1000))
  ok()
end

def main() -> Void
  case Link.parent()
    some(parent) -> other(parent)
    none ->
      case Link.start(["other", "two words"], 2000)
        ok(peer) ->
          case first(peer)
            ok(_) -> puts("done")
            error(e) -> puts(e.message)
          end
        error(e) -> puts(e.message)
      end
  end
end
