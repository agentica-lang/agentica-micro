# What `Phone` and `AndroidCanvas` do in the app, for the check in the simulator,
# which starts it again for each step.
import {AndroidCanvas, Canvas} from "../../boards/android/canvas"
import {Phone} from "../../boards/android/phone"
import {Store} from "../../boards/android/store"

PAGE = "https://example.com/?q=ñ"
REFUSED = [
  "javascript:a", "JavaScript:a", " javascript:a", "java\tscript:a", "data:text/html,a", "blob:a", "file:///a",
  "about:blank", "app-settings:", "HTTPS://example.com", "page.html", "//example.com",
]
LINKS = ["market:x", "mailto:a@example.com", "https://", "http:page.html"]

def main() -> Void
  step = Store.get("step").unwrap_or("0").to_i.unwrap! + 1
  Store.set("step", step.to_s).unwrap!
  puts("step #{step} in #{Phone.language()}")
  Canvas.clear(0xFF203040)
  Canvas.present()
  case step
    1 -> calls()
    2 -> share()
    3 -> leave()
    _ -> open_or_paste(step - 4)
  end
  while true
    puts("shown")
    Canvas.wait(500)
  end
end

def calls() -> Void
  Phone.clipboard_set("copied ñ 😀")
  puts("clipboard #{Phone.clipboard_get().inspect}")
  AndroidCanvas.keyboard(true)
  Phone.sensors(true)
  Phone.vibrate(0)
  Phone.vibrate(200)
  for url in REFUSED
    Phone.open_url(url)
  end
end

def share() -> Void
  Phone.share_text("shared ñ")
  Phone.share_text("shared again")
end

def open_or_paste(link: Int) -> Void
  if link < LINKS.length
    Phone.open_url(LINKS[link])
  else
    paste()
  end
end

# What another app copied, once iOS gives it.
def paste() -> Void
  found = Phone.clipboard_get()
  while found == none
    puts("none")
    Canvas.wait(500)
    found = Phone.clipboard_get()
  end
  puts("clipboard #{found.inspect}")
end

# The app is hidden in the middle of these calls.
def leave() -> Void
  Phone.open_url(PAGE)
  for n in 1..200
    Phone.clipboard_set("copied #{n}")
    _ = Phone.clipboard_get()
    Phone.vibrate(1)
  end
  Phone.share_text("shared")
end
