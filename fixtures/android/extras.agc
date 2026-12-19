import Ui from "../../boards/android/ui"
import {Node} from "../../boards/android/ui"

# One screen for the `Phone` extras of the UI kit: open a page, share, the
# clipboard both ways, a vibration, and the motion sensors as a
# subscription. On a phone: Open leaves for the browser, Share shows the
# chooser, Paste shows what is on the clipboard (Copy puts its text there
# first), Vibrate buzzes, and the reading changes as the phone moves.

enum Msg
  Open
  Share
  Copy
  Paste
  Pasted(Optional[String])
  Vibrate
  ToggleSensors
  Reading(Ui.Reading)
  Done
end

struct Model
  clip: String = "nothing pasted yet"
  reading: String = "no reading yet"
  sensors_on: Bool = true
end

def update(model: Model, msg: Msg) -> Ui.Step[Model, Msg]
  case msg
    Msg.Open -> Ui.Step(model: model, cmds: [Ui.open_url("https://example.com/", Msg.Done)])
    Msg.Share -> Ui.Step(model: model, cmds: [Ui.share_text("Hello from extras", Msg.Done)])
    Msg.Copy -> Ui.Step(model: model, cmds: [Ui.set_clipboard("Copied by extras", Msg.Done)])
    Msg.Paste -> Ui.Step(model: model, cmds: [Ui.clipboard(->(text) { Msg.Pasted(text) })])
    Msg.Pasted(some(text)) -> Ui.Step(model: model.with(clip: text))
    Msg.Pasted(none) -> Ui.Step(model: model.with(clip: "nothing on the clipboard"))
    Msg.Vibrate -> Ui.Step(model: model, cmds: [Ui.vibrate(200, Msg.Done)])
    Msg.ToggleSensors -> Ui.Step(model: model.with(sensors_on: not model.sensors_on))
    Msg.Reading(reading) -> Ui.Step(model: model.with(reading: shown(reading)))
    Msg.Done -> Ui.Step(model: model)
  end
end

def subs(model: Model) -> List[Ui.Sub[Msg]]
  if model.sensors_on
    [Ui.Sub.Sensors(->(reading) { Msg.Reading(reading) })]
  else
    []
  end
end

# Tenths, as an Int: one decimal is enough to see a phone tilt.
def deci(value: Float) -> Int = (value * 10.0).round

def shown(reading: Ui.Reading) -> String
  case reading
    Ui.Reading.Accel(x, y, z) -> "accel #{deci(x)} #{deci(y)} #{deci(z)}"
    Ui.Reading.Gyro(x, y, z) -> "gyro #{deci(x)} #{deci(y)} #{deci(z)}"
  end
end

def toggle_label(on: Bool) -> String
  if on
    "Sensors on"
  else
    "Sensors off"
  end
end

def view(model: Model) -> Node[Msg]
  toggle = toggle_label(model.sensors_on)
  Node.Col([
    Node.Box(Node.Row([Ui.text("Phone extras", Ui.Look.Title), Node.Spacer, Ui.button(toggle, Msg.ToggleSensors)])),
    Ui.text(model.reading, Ui.Look.Note),
    Ui.text("clipboard: #{model.clip}", Ui.Look.Note),
    Ui.button("Open example.com", Msg.Open),
    Ui.button("Share text", Msg.Share),
    Ui.button("Copy text", Msg.Copy),
    Ui.button("Paste", Msg.Paste),
    Ui.button("Vibrate", Msg.Vibrate),
  ])
end

def main() -> Void
  app = Ui.App(model: Model(), update: &update, view: &view, subscriptions: some(&subs))
  _ = Ui.run(app).unwrap!
end
