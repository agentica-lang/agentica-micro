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
import {Phone} from "phone"
import {AndroidCanvas as Android} from "pkg/canvas-android/canvas"
import Loop from "pkg/elm-loop/loop"
import Tree from "pkg/ui/node"
import Kit from "pkg/ui/ui"
import Wire from "pkg/ui/wire"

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

## What a motion sensor says (`Sub.Sensors`): the accelerometer, in m/s²
## including gravity, or the gyroscope, in rad/s. The three numbers are
## the phone's x, y and z axes.
enum Reading
  Accel(Float, Float, Float)
  Gyro(Float, Float, Float)
end

enum Sub[Msg]
  ## The message every so many milliseconds (10 or more). None come while the app is hidden, so a clock reads the time
  ## and does not count them. Each one makes a new tree: with a short period a long press says nothing, as it is past
  ## 64 trees.
  Tick(Int, Msg)
  ## Each reading of the accelerometer and the gyroscope, as it comes, through the function. While the app does not
  ## read, only the last reading of each kind is kept. None come while the app is hidden or paused — the ones queued
  ## at the pause are dropped — and they come again on resume if this subscription is still there. If the phone
  ## refuses the sensors, no reading comes: taking the subscription away and giving it again retries. With several
  ## `Sensors` subscriptions, the last one's function is the one used. Each one makes a new tree, as a tick does.
  Sensors(Fn[Reading, Msg])
end

## Opens `url` as the phone opens a link (the browser for a web page, the app for any other scheme it handles) and
## gives `done` back when the command has run. Nothing opens when no app takes it. Caps and failures are `Phone`'s
## (see `boards/android/phone.agc`): past a cap the command fails with `RUNTIME-HOST` and ends the program.
def open_url[Msg](url: String, done: Msg) -> Loop.Cmd[Msg]
  Loop.Cmd.Run(-> {
    Phone.open_url(url)
    done
  })
end

## Lets the user share `text` with another app, through the phone's own chooser, and gives `done` back when the
## command has run. Caps and failures are `Phone`'s, as in `open_url`.
def share_text[Msg](text: String, done: Msg) -> Loop.Cmd[Msg]
  Loop.Cmd.Run(-> {
    Phone.share_text(text)
    done
  })
end

## Puts `text` on the clipboard, where the user can paste it, and gives `done` back when the command has run. Caps
## and failures are `Phone`'s, as in `open_url`.
def set_clipboard[Msg](text: String, done: Msg) -> Loop.Cmd[Msg]
  Loop.Cmd.Run(-> {
    Phone.clipboard_set(text)
    done
  })
end

## Asks what is on the clipboard now and gives it through `to_msg`: the text, or none when the phone gives nothing,
## as it does for an app in the background. What counts as nothing, and the caps, are `Phone`'s (see
## `boards/android/phone.agc`).
def clipboard[Msg](to_msg: Fn[Optional[String], Msg]) -> Loop.Cmd[Msg]
  Loop.Cmd.Run(-> { to_msg.call(Phone.clipboard_get()) })
end

## Vibrates for `ms` milliseconds (0 does nothing) and gives `done` back when the command has run. Caps and
## failures are `Phone`'s, as in `open_url`.
def vibrate[Msg](ms: Int, done: Msg) -> Loop.Cmd[Msg]
  Loop.Cmd.Run(-> {
    Phone.vibrate(ms)
    done
  })
end

## Runs `app` until a command is `Cmd.Quit`, and gives the last model, or an error when one of its functions stops
## with a runtime error.
def run[M, Msg](app: App[M, Msg]) -> Result[M]
  # If the sensors are on. A cell that only the loop's task uses.
  sensors: Channel[Bool] = Channel.new(1)
  _ = sensors.send(false, 0)
  screen: Kit.Screen[Reading] = Kit.Screen(draw: &draw, next_event: &next_event)
  inner: Kit.App[M, Msg, Reading] = Kit.App(
    model: app.model,
    update: app.update,
    view: app.view,
    cmds: app.cmds,
    back: app.back,
    subscriptions: app.subscriptions.map { |wanted| listening(wanted, sensors) },
  )

  Kit.run(screen, inner)
end

private

def listening[M, Msg](wanted: Fn[M, List[Sub[Msg]]], sensors: Channel[Bool]) -> Fn[M, List[Kit.Sub[Msg, Reading]]]
  ->(model: M) { listened(wanted.call(model), sensors) }
end

def listened[Msg](wanted: List[Sub[Msg]], sensors: Channel[Bool]) -> List[Kit.Sub[Msg, Reading]]
  subs: List[Kit.Sub[Msg, Reading]] = []
  # Only the last `Sensors` counts.
  readings: List[Kit.Sub[Msg, Reading]] = []
  for sub in wanted
    case sub
      Sub.Tick(ms, msg) -> subs = subs.push(Kit.Sub.Tick(ms, msg))
      Sub.Sensors(to_msg) -> readings = [Kit.Sub.Events(to_msg)]
    end
  end

  was = sensors.recv(0).unwrap!
  on = not readings.empty?
  _ = sensors.send(on, 0)
  # Only a change asks the phone: it starts with the sensors off, and
  # asking for what already is would fail where there is no Phone.
  if on != was
    Phone.sensors(on)
  end

  readings + subs
end

# Puts the tree on the screen and gives its version, a new one also when it shows the same as the last: its widgets
# may say something else.
def draw(lines: List[Wire.Line], same: Bool, heard: Int) -> Result[Int]
  if same
    version = Android.same_tree(heard)
    Canvas.present()
    return ok(version)
  end

  version = Android.tree(heard)
  for line in lines
    Android.widget(line.kind, Wire.flags(line), line.value, line.children, line.texts)
  end

  Canvas.present()
  ok(version)
end

def next_event(ms: Int) -> Result[Optional[Kit.Event[Reading]]]
  Canvas.wait(ms)
  case Canvas.event()
    Event.Widget(version, number, serial, value, text) ->
      ok(some(Kit.Event.Widget(version, number, serial, value, text)))
    Event.Back -> ok(some(Kit.Event.Back))
    Event.Sensor(kind, x, y, z) -> ok(some(Kit.Event.Own(reading(kind, x, y, z))))
    _ -> ok(none)
  end
end

# The reading of a `Sensor` event, by its kind: 1 is the gyroscope, anything else the accelerometer.
def reading(kind: Int, x: Float, y: Float, z: Float) -> Reading
  case kind
    1 -> Reading.Gyro(x, y, z)
    _ -> Reading.Accel(x, y, z)
  end
end
