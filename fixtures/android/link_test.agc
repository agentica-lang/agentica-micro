import {Canvas, Event} from "../../boards/android/canvas"

enum Message
  Echo(Int)
  Delayed(Int, Int)
  Forever
  Draw
  WaitClose
end

host module Link
  resource Peer

  def cores() -> Int
  def start(args: List[String], room: Int) -> Result[Peer]
  def parent() -> Optional[Peer]
  def send(peer: Peer, message: Message, timeout_ms: Int) -> Result[Void]
  def recv(peer: Peer, timeout_ms: Int) -> Result[Message]
end

def worker(parent: Link.Peer) -> Void
  while true
    case Link.recv(parent, 5000)
      ok(Message.Echo(n)) -> _ = Link.send(parent, Message.Echo(n + 1), 5000)
      ok(Message.Delayed(ms, n)) ->
        Task.sleep(ms)
        _ = Link.send(parent, Message.Echo(n), 5000)
      ok(Message.Forever) ->
        while true
          Task.sleep(1000)
        end
      ok(Message.Draw) -> Canvas.clear(0)
      ok(Message.WaitClose) ->
        case Link.recv(parent, 5000)
          error(e) -> puts("child #{e.kind}")
          ok(_) -> puts("child ok")
        end
        return
      error(_) -> return
    end
  end
end

def next_mode() -> String
  while true
    case Canvas.event()
      Event.Text(mode) -> return mode
      Event.Idle -> Canvas.wait(1000)
      _ -> next
    end
  end
  ""
end

def wake_test(peer: Link.Peer, ms: Int, n: Int, kind: String) -> Void
  _ = Link.send(peer, Message.Delayed(ms, n), 5000)
  _ = Task.spawn(-> {
    case Link.recv(peer, 5000)
      ok(Message.Echo(v)) -> puts("woke #{v}")
      _ -> puts("bad")
    end
    System.exit(0)
  })
  case kind
    "frame" ->
      Canvas.present_waits(true)
      Canvas.clear(1)
      Canvas.present()
    "wait" -> Canvas.wait(5000)
    _ -> Task.sleep(5000)
  end
end

def start_and_drop() -> Void
  peer = Result.unwrap!(Link.start([], 1024))
  _ = Link.send(peer, Message.WaitClose, 5000)
end

def main() -> Void
  case Link.parent()
    some(parent) -> worker(parent)
    none ->
      mode = next_mode()
      peer = Result.unwrap!(Link.start([], 1024))
      case mode
        "draw" ->
          _ = Link.send(peer, Message.Echo(10), 5000)
          case Result.unwrap!(Link.recv(peer, 5000))
            Message.Echo(n) ->
              Canvas.clear(0xFF000000 + n)
              Canvas.present()
            _ -> return
          end
        "wake_frame" -> wake_test(peer, 30, 99, "frame")
        "wake_wait" -> wake_test(peer, 30, 42, "wait")
        "wake_timer" -> wake_test(peer, 30, 77, "timer")
        "forever" ->
          _ = Link.send(peer, Message.Forever, 5000)
          Canvas.clear(2)
          Canvas.present()
        "hidden" ->
          i = 0
          while true
            _ = Link.send(peer, Message.Echo(i), 5000)
            case Link.recv(peer, 5000)
              ok(Message.Echo(n)) -> i = n
              _ -> return
            end
            Canvas.clear(0xFF000000 + i)
            Canvas.present()
            if Canvas.event() == Event.Back
              return
            end
          end
        "child_canvas" ->
          _ = Link.send(peer, Message.Draw, 5000)
          case Link.recv(peer, 5000)
            error(e) -> puts("#{e.kind}: #{e.message}")
            ok(_) -> puts("unexpected ok")
          end
        "drop_many" ->
          for i in 0...20
            p = Result.unwrap!(Link.start([], 1024))
            _ = Link.send(p, Message.Echo(i), 5000)
            _ = Result.unwrap!(Link.recv(p, 5000))
          end
          puts("dropped 20")
        "drop_closes_child" ->
          start_and_drop()
          Task.sleep(500)
        _ -> return
      end
  end
end
