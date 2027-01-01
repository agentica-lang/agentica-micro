# What `Store` says when the browser keeps nothing (`refused-store.js`): the
# error of a write, and a `get` that fails, as on Android.
import {Store} from "../../boards/android/store"

def say(r: Result[Void]) -> Void
  case r
    ok(_) -> puts("ok")
    error(e) -> puts(e.message.split("\n")[0])
  end
end

def main() -> Void
  say(Store.set("key", "value"))
  say(Store.set("key", "value"))
  say(Store.write_text("file", "text"))
  puts(Store.get("key") == none)
  Store.get("key")
end
