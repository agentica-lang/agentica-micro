import {Store} from "../../boards/android/store"

def show(value: Optional[String]) -> Void
  case value
    some(text) -> puts("some " + text)
    none -> puts("none")
  end
end

def main() -> Void
  show(Store.get("name"))
  Store.set("name", "Ada").unwrap!
  show(Store.get("name"))
  Store.set("name", "Grace").unwrap!
  show(Store.get("name"))
  Store.delete("name").unwrap!
  show(Store.get("name"))
  Store.write_text("notes.txt", "first line\nsecond line").unwrap!
  puts(Store.read_text("notes.txt").unwrap!)
  Store.write_bytes("data.bin", Bytes.from_list([0, 1, 2, 255]).unwrap!).unwrap!
  puts(Store.read_bytes("data.bin").unwrap!.to_a)
  puts(Bytes.decode(Store.asset("hello.txt").unwrap!, "utf-8").unwrap!)
  case Store.read_text("nope.txt")
    ok(text) -> puts("unexpected " + text)
    error(e) -> puts("error " + e.message)
  end
end
