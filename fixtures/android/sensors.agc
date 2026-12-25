import Ui from "../../boards/android/ui"

# Two `Sensors` subscriptions: only the function of the last one is used.

enum Msg
  First(Ui.Reading)
  Last(Ui.Reading)
end

def update(count: Int, msg: Msg) -> Ui.Step[Int, Msg]
  puts(msg)
  Ui.Step(model: count + 1)
end

def subs(_count: Int) -> List[Ui.Sub[Msg]]
  [Ui.Sub.Sensors(->(reading) { Msg.First(reading) }), Ui.Sub.Sensors(->(reading) { Msg.Last(reading) })]
end

def main() -> Void
  app = Ui.App(model: 0, update: &update, view: ->(n: Int) { Ui.text("#{n}") }, subscriptions: some(&subs))
  _ = Ui.run(app).unwrap!
end
