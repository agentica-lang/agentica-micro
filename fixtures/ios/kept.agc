# What `Store` keeps in the app, for the check in the simulator: it ends the first
# run in the middle of a write, and a second one finds what the first one wrote.
import {Canvas} from "../../boards/android/canvas"
import {Store} from "../../boards/android/store"

LENGTH = 1000000
TEXT = "漢字 😀\n"

def main() -> Void
  puts("é #{Store.get("é").inspect}, É #{Store.get("É").inspect}")
  puts("#{file("dir/é")}, #{file("dir/É")}")
  Store.set("é", TEXT).unwrap!
  Store.set("É", "").unwrap!
  Store.write_text("dir/É", TEXT).unwrap!
  texts = ["a" * LENGTH, "b" * LENGTH]
  Store.write_text("dir/é", texts[0]).unwrap!
  puts("shown")
  while true
    for text in texts
      Store.write_text("dir/é", text).unwrap!
      Canvas.clear(0xFF203040)
      Canvas.present()
    end
  end
end

def file(name: String) -> String
  case Store.read_text(name)
    ok(text) ->
      if ["a", "b"].any? do |letter| text == letter * LENGTH end
        "a whole file"
      else
        "a file of #{text.length} letters"
      end
    error(e) -> e.message.split("\n")[0]
  end
end
