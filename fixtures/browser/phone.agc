# Each call of `Phone`, `AndroidCanvas` and `Scene` in a page, which shows what it
# was asked (`phone-page.js`) before the output. The tasks fail one by one.
import {AndroidCanvas} from "pkg/canvas-android/canvas"
import {Phone} from "../../boards/android/phone"
import {Scene} from "../../boards/android/scene"

WHITE = 0xFFFFFFFF

host module Link
  resource Peer

  def start(args: List[String], room: Int) -> Result[Peer]
  def parent() -> Optional[Peer]
  def recv(peer: Peer, timeout_ms: Int) -> Result[String]
end

def open_urls() -> Void
  for url in [
    "https://example.com/?q=ñ", "mailto:a@example.com", "market:x", "javascript:a", "JavaScript:a",
    " javascript:a", "java\tscript:a", "data:text/html,a", "blob:a", "file:///a", "about:blank",
    "page.html", "//example.com", "https://", "http:page.html",
  ]
    Phone.open_url(url)
  end
end

def phone() -> Void
  open_urls()
  Phone.share_text("shared 😀")
  Phone.clipboard_set("copied\n")
  Phone.vibrate(0)
  Phone.vibrate(250)
  Phone.sensors(true)
  Phone.sensors(false)
  puts("clipboard: #{Phone.clipboard_get() == none}")
  puts((1..6).to_a.map do |_| Phone.language() end)
end

def child(call: String) -> Void
  case call
    "Phone" ->
      puts(Phone.language())
    "AndroidCanvas" ->
      puts(AndroidCanvas.vulkan(true))
    _ ->
      puts(Scene.available())
  end
end

def children() -> Void
  for name in ["Phone", "AndroidCanvas", "Scene"]
    peer = Link.start([name], 1000).unwrap!
    case Link.recv(peer, 30000)
      ok(text) -> puts(text)
      error(e) -> puts(e.message.split("\n")[0])
    end
  end
end

def draw() -> Void
  numbers = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 128, 63, 255, 128, 0, 255]
  bytes = [3, 0, 0, 0, 3, 0, 0, 0] + [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0] + numbers + [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0] + numbers
  data = Bytes.from_list(bytes + [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0] + numbers + [0, 0, 1, 0, 2, 0]).unwrap!
  # One more than may live at a time.
  for _ in 0...257
    _ = Scene.mesh(data)
    Task.sleep(0)
  end
  mesh = Scene.mesh(data)
  Scene.camera(0.0, 2.0, 6.0, 0.0, 0.0, 0.0, 60.0)
  Scene.light(0.0, -1.0, -1.0, WHITE, WHITE)
  puts("a mesh, available: #{Scene.available()}")
  # No error, as it was available before.
  puts("drawn: #{Scene.draw(mesh, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, WHITE)}")
  refused = [
    Task.spawn do
      puts(Scene.part(1, mesh, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, WHITE))
    end,
    Task.spawn do
      _ = Scene.mesh(Bytes.from_list([3, 0, 0, 0]).unwrap!)
    end,
    Task.spawn do
      puts(AndroidCanvas.tree(0))
    end,
    Task.spawn do
      puts(AndroidCanvas.same_tree(0))
    end,
    Task.spawn do
      AndroidCanvas.widget(0, 0, 0, 0, [])
    end,
    Task.spawn do
      Phone.vibrate(10001)
    end,
  ]
  Task.sleep(1)
  puts("#{refused.length} tasks failed")
end

def main() -> Void
  case Link.parent()
    some(_) -> child(System.args()[0])
    none ->
      phone()
      AndroidCanvas.keyboard(true)
      puts("vulkan: #{AndroidCanvas.vulkan(true)} #{AndroidCanvas.vulkan(false)}")
      children()
      draw()
  end
end
