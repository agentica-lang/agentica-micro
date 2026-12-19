import {Canvas} from "../../boards/android/canvas"

def main() -> Void
  image = Canvas.image(2, Bytes.from_list([0, 1, 2, 1, 0, 2]).unwrap!, [0, 0xFFFF0000, 0xFF00FF00])
  Canvas.sprite_atlas(image, 0.0, 0.0, 2.0, 3.0, 4294967297, 0, 1, 3, 0.0, 0xFFFFFFFF)
  Canvas.sprite_atlas(image, 0.0, 0.0, 2.0, 3.0, 0, 0, 4294967297, 3, 0.0, 0xFFFFFFFF)
  Canvas.present()
end
