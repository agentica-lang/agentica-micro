import {Screen} from "../../boards/esp32s3/screen"

def play(name: String) -> Void
  case Screen.load_gif(name)
    ok(clip) ->
      Screen.close(clip)
      puts("#{name}: loaded")
    error(e) -> puts("#{name}: #{e.message}")
  end
end

def main() -> Void
  play("demo")
  play("nope")
end
