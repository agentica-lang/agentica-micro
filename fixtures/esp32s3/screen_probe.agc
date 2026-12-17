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
  case Screen.load_gif("nope")
    ok(_) -> puts("load-nope-ok")
    error(_) -> puts("load-nope-error")
  end
  case Screen.load_gif("demo")
    ok(clip) ->
      puts("load-ok")
      case Screen.load_gif("demo")
        ok(_) -> puts("load-again-ok")
        error(_) -> puts("load-again-error")
      end
      case Screen.line(-9999, 2000, 3, 4, 999999, 999)
        ok(_) -> puts("line-ok")
        error(_) -> puts("line-error")
      end
      case Screen.rect(0, 0, 5000, -3, 65535)
        ok(_) -> puts("rect-ok")
        error(_) -> puts("rect-error")
      end
      case Screen.text(0, 0, 42, "hi")
        ok(_) -> puts("text-ok")
        error(_) -> puts("text-error")
      end
      case Screen.present()
        ok(_) -> puts("present-ok")
        error(_) -> puts("present-error")
      end
      case Screen.next(clip)
        ok(-1) -> puts("next-key")
        ok(_) -> puts("next-frame")
        error(_) -> puts("next-error")
      end
      case Screen.next(clip)
        ok(_) -> puts("next-after-key-ok")
        error(_) -> puts("next-after-key-error")
      end
      Screen.close(clip)
      Screen.close(clip)
      puts("close-twice-ok")
      case Screen.load_gif("demo")
        ok(clip2) ->
          Screen.close(clip2)
          puts("load-close-ok")
        error(_) -> puts("reload-error")
      end
    error(_) -> puts("load-error")
  end
end
