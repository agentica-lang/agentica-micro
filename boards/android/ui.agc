## A small UI kit for the Android app: Android's own widgets and an Elm loop.
##
## An app is a model, an `update` that changes it on a message, and a `view` that shows it as a tree of widgets:
##
##     import Ui from "../boards/android/ui"
##     import {Node} from "../boards/android/ui"
##
##     enum Msg
##       Add
##     end
##
##     def update(n: Int, _msg: Msg) -> Ui.Step[Int, Msg] = Ui.Step(model: n + 1)
##
##     def view(n: Int) -> Node[Msg]
##       Node.Box(Node.Col([Ui.text("#{n} taps", Ui.Look.Title), Ui.button("Add one", Msg.Add)]))
##     end
##
##     def main() -> Void
##       app = Ui.App(model: 0, update: &update, view: &view)
##       _ = Ui.run(app).unwrap!
##     end
##
## `view` gives the whole tree each time. The views of Android that show the same part of it stay, with what Android
## keeps in them: how far a list is scrolled, or an animation. A part is the same when it is in the same place of the
## tree and of the same kind. A component of your own is a function that gives a `Node`.
##
## A tree has 2,000 widgets, 256 KiB of text and 50 levels at most: past that the program ends with RUNTIME-HOST.

import {Canvas, Event} from "canvas"
import Loop from "pkg/tui/loop"
import Tree from "ui/node"
import Wire from "ui/wire"

export Loop.Cmd
export Loop.Step
export Tree.Align
export Tree.Look
export Tree.Node
export Tree.Tone
export Tree.button
export Tree.text

## `back` is the message of the phone's back button, which ends an app that has none.
struct App[M, Msg]
  model: M
  update: Fn[M, Msg, Loop.Step[M, Msg]]
  view: Fn[M, Tree.Node[Msg]]
  cmds: List[Loop.Cmd[Msg]] = []
  back: Optional[Msg] = none
end

## Runs `app` until a command is `Cmd.Quit`, and gives the last model, or an error when one of its functions stops
## with a runtime error.
def run[M, Msg](app: App[M, Msg]) -> Result[M]
  # A cell of one value that only the loop's task uses: `draw` puts there the trees it sent, for `update`.
  trees: Channel[List[Sent[Msg]]] = Channel.new(1)
  _ = trees.send([], 0)
  inner: Loop.App[M, Signal[Msg], Wire.Flat[Msg], Event] = Loop.App(
    model: app.model,
    update: ->(model: M, signal: Signal[Msg]) { update(app, trees, model, signal) },
    view: ->(model: M) { Wire.flat(app.view.call(model), Wire.Flat()) },
    subscriptions: ->(_model: M) { [Loop.Sub.Events(->(event: Event) { Signal.Phone(event) })] },
    cmds: app.cmds.map { |cmd| lifted(cmd) },
  )

  backend: Loop.Backend[Wire.Flat[Msg], Event, Seen] = Loop.Backend(
    draw: ->(flat: Wire.Flat[Msg], before: Optional[Seen]) { draw(trees, flat, before) },
    next_event: ->(ms: Int) { next_event(ms) },
  )

  Loop.program(backend, inner)
end

private

# The trees a late press may belong to: the screen has the last one or the one before.
MAX_SENT = 16

enum Signal[Msg]
  Phone(Event)
  App(Msg)
end

# The last tree that the screen got.
struct Seen
  version: Int
  lines: List[Wire.Line]
end

struct Sent[Msg]
  version: Int
  nodes: List[Tree.Node[Msg]]
end

def lifted[Msg](cmd: Loop.Cmd[Msg]) -> Loop.Cmd[Signal[Msg]]
  case cmd
    Loop.Cmd.Run(work) -> Loop.Cmd.Run(-> { Signal.App(work.call()) })
    Loop.Cmd.Suspend(work) -> Loop.Cmd.Suspend(-> { Signal.App(work.call()) })
    Loop.Cmd.Quit -> Loop.Cmd.Quit
  end
end

def update[M, Msg](
  app: App[M, Msg],
  trees: Channel[List[Sent[Msg]]],
  model: M,
  signal: Signal[Msg],
) -> Loop.Step[M, Signal[Msg]]
  said: Optional[Msg] = none
  case signal
    Signal.App(msg) -> said = some(msg)
    Signal.Phone(Event.Widget(version, number)) -> said = message(trees, version, number)
    Signal.Phone(Event.Back) ->
      return Loop.Step(model: model, cmds: [Loop.Cmd.Quit]) if app.back.none?

      said = app.back
    Signal.Phone(_) -> nil
  end

  case said
    some(msg) ->
      after = app.update.call(model, msg)
      Loop.Step(model: after.model, cmds: after.cmds.map { |cmd| lifted(cmd) })
    none -> Loop.Step(model: model)
  end
end

# What the widget says in the tree that the user saw; nothing when that tree is too old.
def message[Msg](trees: Channel[List[Sent[Msg]]], version: Int, number: Int) -> Optional[Msg]
  all = trees.recv(0).unwrap!
  _ = trees.send(all, 0)
  for sent in all
    return Wire.message(sent.nodes[number]) if sent.version == version and number < sent.nodes.size
  end

  none
end

# A tree that shows the same is not sent again: its messages take the place of those it had.
def draw[Msg](trees: Channel[List[Sent[Msg]]], flat: Wire.Flat[Msg], before: Optional[Seen]) -> Result[Seen]
  version = case before
    some(seen) if seen.lines == flat.lines -> seen.version
    _ -> Wire.send(flat.lines)
  end

  others = trees.recv(0).unwrap!.filter { |sent| sent.version != version }
  _ = trees.send(([Sent(version: version, nodes: flat.nodes)] + others).take(MAX_SENT), 0)
  ok(Seen(version: version, lines: flat.lines))
end

def next_event(ms: Int) -> Result[Optional[Event]]
  Canvas.wait(ms)
  event = Canvas.event()
  return ok(none) if event == Event.Idle

  ok(some(event))
end
