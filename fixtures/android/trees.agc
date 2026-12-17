import {Canvas} from "../../boards/android/canvas"
import Ui from "../../boards/android/ui"
import {Node} from "../../boards/android/ui"

# What a tree refuses, each in a task of its own, and then a view that goes
# past the levels of a tree.

def refused(body: Fn[Void]) -> Void
  result: Result[Bool] = Task.await(
    Task.spawn do
      body.call()
      ok(true)
    end,
  )

  case result
    ok(_) -> puts("taken")
    error(e) -> puts(e.message)
  end
end

def update(_model: Int, msg: Int) -> Ui.Step[Int, Int] = Ui.Step(model: msg)

def nested(_model: Int) -> Node[Int]
  node: Node[Int] = Ui.text("a")
  for _ in 0...60
    node = Node.Row([node])
  end

  node
end

def main() -> Void
  refused(-> { Canvas.same_tree(0) })
  refused(-> { Canvas.widget(5, 0, 0, 0, ["no tree"]) })
  Canvas.tree(0)
  Canvas.widget(1, 0, 0, 2, [])
  refused(-> { Canvas.rect(0.0, 0.0, 1.0, 1.0, 0.0, 1) })
  refused(-> { Canvas.widget(99, 0, 0, 0, []) })
  refused(-> { Canvas.present() })
  Canvas.clear(7)
  Canvas.present()
  _ = Ui.run(Ui.App(model: 0, update: &update, view: &nested)).unwrap!
end
