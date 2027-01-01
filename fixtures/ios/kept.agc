# What `Store` and `Phone` do in the app, for the check in the simulator. The
# first run writes until the check ends it in the middle, the second one finds
# what that wrote and shares a text, and the third one opens a page.
import {Canvas} from "../../boards/android/canvas"
import {Phone} from "../../boards/android/phone"
import {Store} from "../../boards/android/store"

LENGTH = 1000000

def main() -> Void
  run = Store.get("run").unwrap_or("0").to_i.unwrap! + 1
  puts("run #{run} in #{Phone.language()}")
  puts("text #{Store.get("ñ/Ñ").inspect}, #{file()}")
  Store.set("run", run.to_s).unwrap!
  Store.set("ñ/Ñ", "漢字 😀\n").unwrap!
  Phone.clipboard_set("copied ñ")
  puts("clipboard #{Phone.clipboard_get().inspect}")
  Canvas.clear(0xFF203040)
  Canvas.present()
  case run
    1 -> write()
    2 -> Phone.share_text("shared ñ")
    _ -> Phone.open_url("https://example.com/?q=ñ")
  end
  puts("shown")
  while true
    Canvas.wait(500)
  end
end

def write() -> Void
  texts = ["a" * LENGTH, "b" * LENGTH]
  Store.write_text("dir/file", texts[0]).unwrap!
  puts("shown")
  while true
    for text in texts
      Store.write_text("dir/file", text).unwrap!
      Canvas.clear(0xFF203040)
      Canvas.present()
    end
  end
end

def file() -> String
  case Store.read_text("dir/file")
    ok(text) ->
      if ["a", "b"].any? do |letter| text == letter * LENGTH end
        "a whole file"
      else
        "a file of #{text.length} letters"
      end
    error(e) -> e.message.split("\n")[0]
  end
end
