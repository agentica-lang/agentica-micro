import Ui from "../../boards/android/ui"
import {Node} from "../../boards/android/ui"

# A list that grows and shrinks, with Android's own widgets, and a web page
# at the end. `update` prints each message.

enum Msg
  Add
  Drop(Int)
  Web(Ui.WebEvent)
end

struct Model
  next: Int
  items: List[Int]
end

def update(model: Model, msg: Msg) -> Ui.Step[Model, Msg]
  puts(msg)
  after = case msg
    Msg.Add -> Model(next: model.next + 1, items: model.items.push(model.next))
    Msg.Drop(item) -> model.with(items: model.items.filter { |each| each != item })
    Msg.Web(_) -> model
  end

  Ui.Step(model: after)
end

def view(model: Model) -> Node[Msg]
  Node.Col([
    Node.Box(Node.Row([Ui.text("Ñandú 😀", Ui.Look.Title), Node.Spacer, Ui.button("Add", Msg.Add)])),
    Node.Scroll("items", Node.Col(model.items.map(&row))),
    Ui.text("#{model.items.size} items", Ui.Look.Note, Ui.Align.Middle),
    Ui.web("page", "https://example.com/", ->(event) { Msg.Web(event) }),
  ])
end

def row(item: Int) -> Node[Msg]
  name: Node[Msg] = Node.Fill(Ui.text("Item #{item}, with a name that is longer than its room"))
  Node.Box(Node.Row([name, Ui.button("Drop", Msg.Drop(item), Ui.Tone.Quiet, item != 2)]))
end

def main() -> Void
  _ = Ui.run(Ui.App(model: Model(next: 4, items: [1, 2, 3]), update: &update, view: &view)).unwrap!
end
