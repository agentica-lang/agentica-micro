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
## tree and of the same kind. A component of your own is a function that gives a `Node`. A part in a variable needs its
## type: `title: Node[Msg] = Ui.text("Hello")`.
##
## A press is for the widget that the finger came down on, also when the tree changes before it lifts. It says
## nothing when no button is in that place any more, or past 64 new trees in that time. A slider held still for so long
## says nothing more either, until the finger is down again.
##
## A widget with a value shows the one of the model, once the app has answered all that the user did with it. So what is
## typed fast is never lost, and an app may refuse a value: the widget goes back to the one of the model.
##
## A tree has 2,000 widgets, 256 KiB of text and 14 levels at most: past that the program ends with RUNTIME-HOST.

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
export Tree.WebEvent
export Tree.button
export Tree.checkbox
export Tree.choice
export Tree.field
export Tree.progress
export Tree.slider
export Tree.text
export Tree.toggle
export Tree.web

## What `run` runs: the first model, how a message changes it and what it shows. `cmds` are the commands to run at the
## start, and `back` is the message of the phone's back button, which ends an app that has none. `subscriptions` gives
## what the app listens to while it has that model.
struct App[M, Msg]
  model: M
  update: Fn[M, Msg, Loop.Step[M, Msg]]
  view: Fn[M, Tree.Node[Msg]]
  cmds: List[Loop.Cmd[Msg]] = []
  back: Optional[Msg] = none
  subscriptions: Optional[Fn[M, List[Sub[Msg]]]] = none
end

enum Sub[Msg]
  ## The message every so many milliseconds (10 or more). None come while the app is hidden, so a clock reads the time
  ## and does not count them. Each one makes a new tree: with a short period a long press says nothing, as it is past
  ## 64 trees.
  Tick(Int, Msg)
end

## Runs `app` until a command is `Cmd.Quit`, and gives the last model, or an error when one of its functions stops
## with a runtime error.
def run[M, Msg](app: App[M, Msg]) -> Result[M]
  # A cell of one value that only the loop's task uses: `draw` puts there the trees it sent, for `update`.
  trees: Channel[List[Sent[Msg]]] = Channel.new(1)
  _ = trees.send([], 0)
  inner: Loop.App[Kit[M], Signal[Msg], Picture[Msg], Event] = Loop.App(
    model: Kit(model: app.model),
    update: ->(kit: Kit[M], signal: Signal[Msg]) { update(app, trees, kit, signal) },
    view: ->(kit: Kit[M]) {
      Picture(flat: Wire.flat(app.view.call(kit.model), Wire.Flat()), count: kit.count, heard: kit.heard)
    },
    subscriptions: ->(kit: Kit[M]) { subscriptions(app, kit.model) },
    cmds: app.cmds.map { |cmd| lifted(cmd) },
  )

  backend: Loop.Backend[Picture[Msg], Event, Seen] = Loop.Backend(
    draw: ->(picture: Picture[Msg], before: Optional[Seen]) { draw(trees, picture, before) },
    next_event: ->(ms: Int) { next_event(ms) },
  )

  case Loop.program(backend, inner)
    ok(kit) -> ok(kit.model)
    error(e) -> error(e.message)
  end
end

private

# The trees a press may belong to: it is for the one that was on the screen when the finger came down.
MAX_SENT = 64

# `count` goes up with each thing to answer, and `heard` is the number of the last value that a widget sent.
struct Kit[M]
  model: M
  count: Int = 0
  heard: Int = 0
end

struct Picture[Msg]
  flat: Wire.Flat[Msg]
  count: Int
  heard: Int
end

enum Signal[Msg]
  Phone(Event)
  App(Msg)
end

# The last tree that the screen got.
struct Seen
  count: Int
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

def subscriptions[M, Msg](app: App[M, Msg], model: M) -> List[Loop.Sub[Signal[Msg], Event]]
  events: List[Loop.Sub[Signal[Msg], Event]] = [Loop.Sub.Events(->(event: Event) { Signal.Phone(event) })]
  case app.subscriptions
    some(wanted) -> events + wanted.call(model).map { |sub| tick(sub) }
    none -> events
  end
end

def tick[Msg](sub: Sub[Msg]) -> Loop.Sub[Signal[Msg], Event]
  case sub
    Sub.Tick(ms, msg) -> Loop.Sub.Tick(ms, Signal.App(msg))
  end
end

def update[M, Msg](
  app: App[M, Msg],
  trees: Channel[List[Sent[Msg]]],
  kit: Kit[M],
  signal: Signal[Msg],
) -> Loop.Step[Kit[M], Signal[Msg]]
  said: Optional[Msg] = none
  case signal
    Signal.App(msg) -> said = some(msg)
    Signal.Phone(Event.Widget(version, number, serial, value, text)) ->
      said = message(trees, version, number, value, text)
      if serial > 0
        kit = kit.with(count: kit.count + 1, heard: serial)
      end
    Signal.Phone(Event.Back) ->
      return Loop.Step(model: kit, cmds: [Loop.Cmd.Quit]) if app.back.none?

      said = app.back
    Signal.Phone(_) -> nil
  end

  case said
    some(msg) ->
      after = app.update.call(kit.model, msg)
      Loop.Step(model: kit.with(model: after.model, count: kit.count + 1), cmds: after.cmds.map { |cmd| lifted(cmd) })
    none -> Loop.Step(model: kit)
  end
end

# What the widget says in the tree that the user saw; nothing when that tree is too old. The tree goes first, so one in
# use stays: a finger on a slider makes a new tree with each move.
def message[Msg](trees: Channel[List[Sent[Msg]]], version: Int, number: Int, value: Int, text: String) -> Optional[Msg]
  all = trees.recv(0).unwrap!
  seen = all.filter { |sent| sent.version == version }
  _ = trees.send(seen + all.filter { |sent| sent.version != version }, 0)
  for sent in seen
    return Wire.message(sent.nodes[number], value, text) if number < sent.nodes.size
  end

  none
end

# With no message since the last tree there is nothing to show.
def draw[Msg](trees: Channel[List[Sent[Msg]]], picture: Picture[Msg], before: Optional[Seen]) -> Result[Seen]
  lines = picture.flat.lines
  same = false
  case before
    some(seen) ->
      return ok(seen) if seen.count == picture.count

      same = seen.lines == lines
    none -> nil
  end

  version = Wire.send(lines, same, picture.heard)
  others = trees.recv(0).unwrap!
  _ = trees.send(([Sent(version: version, nodes: picture.flat.nodes)] + others).take(MAX_SENT), 0)
  ok(Seen(count: picture.count, lines: lines))
end

def next_event(ms: Int) -> Result[Optional[Event]]
  Canvas.wait(ms)
  event = Canvas.event()
  return ok(none) if event == Event.Idle

  ok(some(event))
end
