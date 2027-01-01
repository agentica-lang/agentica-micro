# What `Phone` and `AndroidCanvas` do in the app, for the check in the simulator,
# which starts it again for each step.
import {AndroidCanvas, Canvas} from "../../boards/android/canvas"
import {Phone} from "../../boards/android/phone"
import {Store} from "../../boards/android/store"

REFUSED = [
  "javascript:a", "JavaScript:a", " javascript:a", "java\tscript:a", "data:text/html,a", "blob:a", "file:///a",
  "about:blank", "app-settings:", "HTTPS://example.com", "page.html", "//example.com",
]
# The last one is for the server of the check.
LINKS = ["market:x", "mailto:a@example.com", "https://", "http://127.0.0.1:8276/a b?a=1%20b&q=ñ"]

def main() -> Void
  # Before anything else, as iOS may not be ready to ask.
  copied = Phone.clipboard_get()
  step = Store.get("step").unwrap_or("0").to_i.unwrap! + 1
  Store.set("step", step.to_s).unwrap!
  puts("step #{step} in #{Phone.language()}")
  Canvas.clear(0xFF203040)
  Canvas.present()
  case step
    1 -> calls()
    2 -> share()
    3 -> leave()
    8 -> paste(copied)
    9 -> share()
    _ -> Phone.open_url(LINKS[step - 4])
  end
  while true
    puts("shown")
    Canvas.wait(500)
  end
end

def calls() -> Void
  Phone.clipboard_set("copied ñ 😀")
  puts("clipboard #{Phone.clipboard_get().inspect}")
  same = (1..50).to_a.all? do |n|
    Phone.clipboard_set("copied #{n}")
    Phone.clipboard_get() == some("copied #{n}")
  end

  puts("each one: #{same}")
  AndroidCanvas.keyboard(true)
  Phone.sensors(true)
  Phone.vibrate(0)
  Phone.vibrate(200)
  for url in REFUSED
    Phone.open_url(url)
  end
end

# Only the first one shows, until the user closes it.
def share() -> Void
  Phone.share_text("shared ñ")
  while true
    Phone.share_text("shared again")
    puts("shown")
    Canvas.wait(500)
  end
end

# What another app copied, each time that it is another text.
def paste(first: Optional[String]) -> Void
  copied = first
  puts("clipboard #{copied.inspect}")
  while true
    Canvas.wait(500)
    found = Phone.clipboard_get()
    if found != copied
      copied = found
      puts("clipboard #{copied.inspect}")
    end
    puts("shown")
  end
end

# The app is hidden in the middle of these calls.
def leave() -> Void
  Phone.open_url("https://example.com/?q=ñ")
  for n in 1..200
    Phone.clipboard_set("copied #{n}")
    _ = Phone.clipboard_get()
    Phone.vibrate(1)
  end
  Phone.share_text("shared")
end
