import {fail} from "./std/location"

def main() -> Void
  case fail()
    error(e) -> puts(e.location)
    ok(n) -> puts(n)
  end
end
