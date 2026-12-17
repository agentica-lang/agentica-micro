import Ui from "../../boards/android/ui"
import {Node} from "../../boards/android/ui"

# A form with each widget that has a value. `update` prints each message, and
# refuses a name of more than 8 characters and a level above 8.

enum Msg
  On(Bool)
  Size(Int)
  Level(Float)
  Name(String)
  Secret(String)
end

struct Model
  on: Bool = false
  size: Int = 1
  level: Float = 5.0
  name: String = "ñ😀"
  secret: String = ""
end

def update(model: Model, msg: Msg) -> Ui.Step[Model, Msg]
  puts(msg)
  Ui.Step(model: changed(model, msg))
end

def changed(model: Model, msg: Msg) -> Model
  case msg
    Msg.On(on) -> model.with(on: on)
    Msg.Size(size) -> model.with(size: size)
    Msg.Level(level) if level <= 8.0 -> model.with(level: level)
    Msg.Name(name) if name.length <= 8 -> model.with(name: name)
    Msg.Secret(secret) -> model.with(secret: secret)
    Msg.Level(_), Msg.Name(_) -> model
  end
end

def view(model: Model) -> Node[Msg]
  Node.Scroll(
    "form",
    Node.Box(
      Node.Col([
        Ui.field("name", model.name, ->(name) { Msg.Name(name) }, "Name"),
        Ui.field("secret", model.secret, ->(secret) { Msg.Secret(secret) }, "Password", not model.on),
        Ui.toggle("Show the password", model.on, ->(on) { Msg.On(on) }),
        Ui.checkbox("Show the password", model.on, ->(on) { Msg.On(on) }),
        Ui.choice(["S", "M", "日本"], model.size, ->(size) { Msg.Size(size) }),
        Ui.choice(["1", "2", "3", "4", "5"], model.size, ->(size) { Msg.Size(size) }, model.on),
        Ui.choice([], 3, ->(size) { Msg.Size(size) }),
        Node.Row([Ui.text("Level"), Ui.slider(model.level, 0.0, 10.0, ->(level) { Msg.Level(level) })]),
        Ui.progress(model.level / 10.0),
        Ui.slider(1.0e308, -1.0e308, 1.0e308, ->(level) { Msg.Level(level) }),
      ]),
    ),
  )
end

def main() -> Void
  _ = Ui.run(Ui.App(model: Model(), update: &update, view: &view)).unwrap!
end
