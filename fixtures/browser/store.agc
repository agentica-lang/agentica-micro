# What `Store` keeps in a page: a second run finds what the first one wrote.
# The long ones are as long as they may be, and "over" has one byte more.
import {Store} from "../../boards/android/store"

WAIT = 30000
LONG_KEY = "😀" * 64
LONG_FILE = "d" * 127 + "/" + "ñ" * 64
MIB = 1048576
# A byte order mark, which a browser takes out of a text.
MARK = String.from_bytes(Bytes.from_list([0xEF, 0xBB, 0xBF]).unwrap!).unwrap!
NUL = String.from_bytes(Bytes.from_list([0]).unwrap!).unwrap!

host module Link
  resource Peer

  def start(args: List[String], room: Int) -> Result[Peer]
  def parent() -> Optional[Peer]
  def send(peer: Peer, message: String, timeout_ms: Int) -> Result[Void]
  def recv(peer: Peer, timeout_ms: Int) -> Result[String]
end

def found(key: String) -> String
  case Store.get(key)
    some(text) ->
      if text.length > 12
        "#{text.length} characters"
      else
        text.inspect
      end
    none -> "none"
  end
end

def file(name: String) -> String
  case Store.read_bytes(name)
    ok(bytes) -> "#{bytes.length} bytes, #{bytes.to_a.sum} in all"
    error(e) -> first_line(e.message)
  end
end

def first_line(text: String) -> String = text.split("\n")[0]

def say(what: String, r: Result[Void]) -> Void
  case r
    ok(_) -> puts("#{what}: ok")
    error(e) -> puts("#{what}: #{first_line(e.message)}")
  end
end

def look() -> Void
  puts("runs #{found("runs")}, text #{found("text")}, empty #{found("empty")}")
  puts("long key #{found(LONG_KEY)}, mark #{found(MARK + "text")}, both #{found("both")}")
  puts("long file: #{file(LONG_FILE)}")
  puts("empty file: #{file("empty")}")
end

def write() -> Void
  say("text", Store.set("text", "ñ 漢字 😀\n\t"))
  say("empty", Store.set("empty", ""))
  say("long key", Store.set(LONG_KEY, "x" * 65536))
  say("mark", Store.set(MARK + "text", "other"))
  say("long file", Store.write_bytes(LONG_FILE, ("x" * (MIB - 1) + "\n").bytes))
  say("empty file", Store.write_text("empty", ""))
  tasks = [Task.spawn(&both, "first"), Task.spawn(&both, "second")]
  for task in tasks
    Task.await(task)
  end
end

def both(value: String) -> Void
  Store.set("both", value).unwrap!
end

# More than the page holds at once.
def many() -> Void
  value = ("x" * MIB).bytes
  tasks = (1..6).to_a.map do |n|
    Task.spawn do
      Store.write_bytes("many/#{n}", value).unwrap!
    end
  end
  for task in tasks
    Task.await(task)
  end
  puts((1..6).to_a.map do |n| Store.read_bytes("many/#{n}").unwrap!.length end)
end

def refused() -> Void
  say("over the key", Store.set(LONG_KEY + "x", ""))
  say("over the value", Store.set("text", "x" * 65537))
  say("a NUL", Store.set("text", "a#{NUL}b"))
  say("over the file", Store.write_text("empty", "x" * (MIB + 1)))
  for name in ["", "../up", "a/../b", "/root", "a\\b", "a//b"]
    say(name.inspect, Store.write_text(name, "x"))
  end
  puts("none: #{file("none")}")
end

def assets() -> Void
  puts(Store.asset("large").unwrap!.length)
  for name in ["texts/a+b%.txt", "none", "texts", "../program.agcb", "over"]
    case Store.asset(name)
      ok(bytes) -> puts(String.from_bytes(bytes).unwrap!.strip)
      error(e) -> puts("#{name}: #{first_line(e.message)}")
    end
  end
end

def other() -> Void
  peer = Link.start([], 1000).unwrap!
  puts("another VM: #{Link.recv(peer, WAIT).unwrap!}")
end

# The one that is cancelled waits for nothing, and the last write is there when
# the page goes away at once.
def main() -> Void
  case Link.parent()
    some(parent) ->
      case Store.set("text", "of another VM")
        ok(_) -> Link.send(parent, "ok", WAIT).unwrap!
        error(e) -> Link.send(parent, first_line(e.message), WAIT).unwrap!
      end
    none ->
      look()
      write()
      many()
      refused()
      assets()
      other()
      Store.delete("none").unwrap!
      Store.set("gone", "x").unwrap!
      Store.delete("gone").unwrap!
      puts("gone: #{found("gone")}")
      late = Task.spawn(&both, "second")
      Task.sleep(0)
      Task.cancel(late)
      look()
      Store.set("runs", "1").unwrap!
  end
end
