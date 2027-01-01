# Two VMs that write and draw nothing, until the language of the browser is `xx`:
# `still.py` hides the page before this first frame.
import {Canvas} from "../../boards/android/canvas"
import {Phone} from "../../boards/android/phone"

host module Link
  resource Peer

  def start(args: List[String], room: Int) -> Result[Peer]
  def parent() -> Optional[Peer]
end

def main() -> Void
  case Link.parent()
    some(_) -> write("c")
    none ->
      peers = [Link.start([], 100).unwrap!]
      drawing = Task.spawn do
        while Phone.language() != "xx"
          Task.sleep(5)
        end
        Canvas.clear(0xFF203040)
        Canvas.present()
      end
      write("F")
      Task.await(drawing)
      puts("#{peers.length}")
  end
end

def write(letter: String) -> Void
  while true
    Task.sleep(5)
    puts(letter)
  end
end
