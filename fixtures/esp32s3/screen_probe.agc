import {Screen} from "../../boards/esp32s3/screen"

def main() -> Void
  case Screen.mode("draw")
    ok(_) -> puts("mode-draw-ok")
    error(_) -> puts("mode-draw-error")
  end
  case Screen.mode("bogus")
    ok(_) -> puts("mode-bogus-ok")
    error(_) -> puts("mode-bogus-error")
  end
  case Screen.open()
    ok(clip) ->
      puts("open-ok")
      case Screen.open()
        ok(_) -> puts("open-again-ok")
        error(_) -> puts("open-again-error")
      end
      Screen.line(-9999, 2000, 3, 4, 999999, 999).unwrap!()
      Screen.rect(0, 0, 5000, -3, 65535).unwrap!()
      Screen.text(0, 0, 42, "hi").unwrap!()
      Screen.present().unwrap!()
      puts("draw-ok")
      case Screen.next(clip)
        ok(-1) -> puts("next-key")
        ok(_) -> puts("next-frame")
        error(_) -> puts("next-error")
      end
      case Screen.next(clip)
        ok(_) -> puts("next-after-key-ok")
        error(_) -> puts("next-after-key-error")
      end
    error(_) -> puts("open-error")
  end
end
