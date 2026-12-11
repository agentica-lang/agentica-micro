enum Mode
  Fast
  Slow
end

enum Entry
  Empty
  Full(Int, String)
end

struct Config
  z: Optional[Optional[Int]]
  a: JSON.Field[Int]
  entry: Entry
  mode: Mode
end

def main() -> Void
  puts(JSON.encode(Config(z: some(none), a: JSON.Field.Absent, entry: Entry.Empty, mode: Mode.Fast)))
  puts(JSON.encode(Config(z: some(some(0)), a: JSON.Field.Null, entry: Entry.Full(5, "a"), mode: Mode.Slow)))
  puts(JSON.encode(Config(z: none, a: JSON.Field.Value(9), entry: Entry.Empty, mode: Mode.Fast)))
  puts(JSON.from(Config(z: some(none), a: JSON.Field.Absent, entry: Entry.Full(5, "a"), mode: Mode.Slow)))
  puts(JSON.from(Config(z: none, a: JSON.Field.Value(9), entry: Entry.Empty, mode: Mode.Fast)))
  puts(JSON.encode({"z": [1.0, -0.0], "a": [1e-5]}))
  value = JSON.parse("{\"x\":1,\"z\":[-0.0]}").unwrap!
  puts(value)
  puts(value.inspect)
  puts("#{value}")
end
