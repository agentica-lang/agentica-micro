---
title: Android
weight: 3
description: Build and install an Android app written in Agentica, and write its screen.
---

An Android app written in Agentica is one APK with the VM inside it and one
compiled program. The program draws with Android's own widgets (`Ui`), or on a
canvas for drawings and games (`Canvas`), and may choose for each screen. The
app is for arm64 (`aarch64-linux-android`) and runs on Android 8.0 (API 26) or
later.

This page goes in this order: build a first app, write one with widgets, draw
with `Canvas`, use the rest of the phone, and publish the app. For a game, the
packages, a sample and the recipes of
[game-kit](https://github.com/agentica-lang/game-kit) are a good start.

The repository has a demo: a menu with a 3D cube, fireworks, bouncing balls,
finger paint and the widgets
([`fixtures/android/hub.agc`](https://github.com/agentica-lang/agentica-micro/blob/main/fixtures/android/hub.agc)).
CI tests the Rust side and the way Java reads a frame. The views of the widgets
have no automated test: they are tried by hand on a phone, with the list in
[targets.md](https://github.com/agentica-lang/agentica-micro/blob/main/.agents/skills/micro-development/references/targets.md).

## What you need

The app is built from a checkout of agentica-micro, and your program lives in
it, because it imports the UI kit from `boards/android/`. The build script
uses the Linux x86_64 Android NDK.

| Tool | Version |
| --- | --- |
| Rust, with [rustup](https://rustup.rs) | the toolchain of `rust-toolchain.toml`; the `aarch64-linux-android` target is added by the build |
| [just](https://just.systems) | 1.21.0, as CI |
| [agentica](https://www.agentica-lang.com/agentica/) | 0.49.0 or newer |
| A JDK | 17 or newer (`javac`, `jar`, `keytool`) |
| Android build-tools | 35.0.0 |
| Android platform | `android-36` |
| Android NDK | 27.2.12479018 |
| Android platform-tools | `adb` |

Install the Android parts with `sdkmanager` (from the
[command line tools](https://developer.android.com/studio#command-line-tools-only)).
The build looks for them under `ANDROID_HOME`, or `~/android/sdk` when it is
not set. `sdkmanager` asks you to accept the licenses first:

```sh
export ANDROID_HOME=$HOME/android/sdk
sdkmanager --sdk_root=$ANDROID_HOME --licenses
sdkmanager --sdk_root=$ANDROID_HOME --install \
  "build-tools;35.0.0" "platforms;android-36" \
  "ndk;27.2.12479018" "platform-tools"
```

On the phone, turn on developer options and USB debugging, and connect it.
The phone asks "Allow USB debugging?" the first time: allow it. Check that
`adb devices` lists the phone as `device`, not `unauthorized`.

## A first app

An app is a model, an `update` that changes it on a message, and a `view` that
shows it. Save this as `counter.agc` in the root of the checkout. Run all the
commands of this page there too:

```agentica
import Ui from "boards/android/ui"
import {Node} from "boards/android/ui"

enum Msg
  Add
  Reset
end

def update(count: Int, msg: Msg) -> Ui.Step[Int, Msg]
  case msg
    Msg.Add -> Ui.Step(model: count + 1)
    Msg.Reset -> Ui.Step(model: 0)
  end
end

def view(count: Int) -> Node[Msg]
  title: Node[Msg] = Ui.text("Counter", Ui.Look.Title)
  taps: Node[Msg] = Ui.text("#{count} taps")
  add = Ui.button("Add one", Msg.Add)
  reset = Ui.button("Reset", Msg.Reset, Ui.Tone.Quiet, count > 0)
  Node.Box(Node.Col([title, taps, Node.Row([add, reset])]))
end

def main() -> Void
  app = Ui.App(model: 0, update: &update, view: &view)
  _ = Ui.run(app).unwrap!
end
```

Install the packages that the UI kit uses, `ui` and `elm-loop`, compile, then
build, install and start the app on the connected phone:

```sh
agentica install
agentica compile counter.agc -o counter.agcb
just android-run counter.agcb
```

`just android-run` builds the app first, so the first run takes a while: it
compiles the VM for the phone. `just android counter.agcb` is only for the
file: it builds `target/android/agentica-micro.apk`, signed with the debug key
of the Android tools (it makes one if there is none), and installs nothing.
`just android counter.agcb x86_64` builds it for an emulator.

## Name, icon and files

The app is `com.agenticalang.micro`, named "Agentica Micro", so an install
replaces the program that was there before. Another id makes another app, which
is on the phone beside it and has its own `Store`:

```sh
MICRO_APP_ID=com.example.counter MICRO_APP_LABEL="Counter" just android-run counter.agcb
```

An id is two or more parts joined by dots, each a letter and then letters,
digits or `_`. `just android`, `android-run`, `android-bundle` and
`profile-android` take all the variables `MICRO_APP_*`: the rest are in
[An app for a store](#an-app-for-a-store).

`MICRO_APP_RES` is a `res` folder of Android with the icon of the app,
`drawable/icon.xml` or `drawable/icon.png`. A resource takes the place of the
one of the VM with the same name, whatever its file is called. A style is
merged: it keeps the items of the VM that it does not set. The folder can have
more, such as the two layers of an adaptive icon:

```sh
MICRO_APP_RES=res just android-run counter.agcb
```

A relative `MICRO_APP_RES` starts at the folder where you run `just`, but the
program at the root of the repository. From another folder, give the program
with its full path.

The files of the app, such as pictures and sounds, go in a folder `assets`
beside the program (the `.agcb`), and the build takes them all. `Canvas.load`,
`Sound.load` and `Store.asset` read them by their path in that folder.

## How the loop works

This is the Elm loop of
[elm-loop](https://www.agentica-lang.com/packages/elm-loop/), with a
phone as its screen. `Ui.run` shows `view(model)`. A press on a button, or a
new value of a widget, gives a message to `update`, which gives the next model,
and the screen shows `view` again.

- `view` gives the whole tree each time. Android keeps its views for the parts
  that stay in the same place and are of the same kind, so a list keeps how
  far it was scrolled.
- A press is for the widget that was on the screen when the finger came down,
  also if the tree changes before it lifts.
- `Ui.Step(model: m, cmds: [...])` can also give commands: `Ui.Cmd.Run(fn)`
  calls `fn` in a task and gives its result to `update` as a message, and
  `Ui.Cmd.Quit` ends the app.
- A `subscriptions` function of the model can ask for messages of the clock or
  of the sensors (see [Ticks](#ticks)).
- The back button ends the app, except that with a field's keyboard open the
  first press closes the keyboard. To get a message of it, give
  `back: some(msg)` to `Ui.App`.
- `Ui.run` gives the last model when the app ends, or an error when `update`
  or `view` stops with a runtime error.

`Ui.App` also has `cmds`, the commands to run at the start. The details are in
[`boards/android/ui.agc`](https://github.com/agentica-lang/agentica-micro/blob/main/boards/android/ui.agc).

## Layout

| Node | What it does |
| --- | --- |
| `Node.Row(children)` | Side by side, each as wide as it needs. |
| `Node.Col(children)` | One under another, each with the whole width. |
| `Node.Box(child)` | A child on a panel. |
| `Node.Fill(child)` | A child that takes the room the others leave. |
| `Node.Spacer` | Free room that fills. |
| `Node.Scroll(key, child)` | A child that may be taller than the screen. In a row or a column it fills, with no `Fill` around it. |

When the children of a row do not fit, the last ones get less room or none: put
`Node.Fill` around the one that should give way, such as a long text. A scroll
keeps its place while the tree changes; with another key it is another scroll,
and starts at its top.

A component of your own is a function that gives a `Node`. This list has one
for the header and one for each row:

```agentica
import Ui from "boards/android/ui"
import {Node} from "boards/android/ui"

enum Msg
  Add
  Drop(Int)
  Quit
end

struct Model
  next: Int
  items: List[Int]
end

def update(model: Model, msg: Msg) -> Ui.Step[Model, Msg]
  case msg
    Msg.Add ->
      items = model.items.push(model.next)
      Ui.Step(model: Model(next: model.next + 1, items: items))
    Msg.Drop(item) ->
      items = model.items.filter { |each| each != item }
      Ui.Step(model: model.with(items: items))
    Msg.Quit -> Ui.Step(model: model, cmds: [Ui.Cmd.Quit])
  end
end

def header(count: Int) -> Node[Msg]
  title: Node[Msg] = Ui.text("Items: #{count}", Ui.Look.Title)
  Node.Box(Node.Row([title, Node.Spacer, Ui.button("Add", Msg.Add)]))
end

def entry(item: Int) -> Node[Msg]
  name: Node[Msg] = Node.Fill(Ui.text("Item #{item}, with a long name"))
  Node.Box(Node.Row([name, Ui.button("Drop", Msg.Drop(item), Ui.Tone.Quiet)]))
end

def view(model: Model) -> Node[Msg]
  Node.Col([
    header(model.items.size),
    Node.Scroll("items", Node.Col(model.items.map(&entry))),
    Ui.button("Quit", Msg.Quit),
  ])
end

def main() -> Void
  model = Model(next: 1, items: [])
  app = Ui.App(model: model, update: &update, view: &view)
  _ = Ui.run(app).unwrap!
end
```

Compile and run it as `counter.agc` above.

## Widgets

| Widget | Call | Notes |
| --- | --- | --- |
| Text | `Ui.text(text, look, align)` | One line, cut with "…" where it does not fit. |
| Button | `Ui.button(label, msg, tone, enabled)` | Gives `msg` to `update` when pressed. |
| Toggle | `Ui.toggle(label, on, change, enabled)` | A switch. |
| Checkbox | `Ui.checkbox(label, on, change, enabled)` | A mark. |
| Choice | `Ui.choice(options, selected, change, enabled)` | One of some options: up to 4 side by side, more as a list. |
| Slider | `Ui.slider(value, low, high, change, enabled)` | A number from `low` to `high` in 1,000 steps. In a row it fills. |
| Progress | `Ui.progress(done)` | How much is done, from 0.0 to 1.0. In a row it fills. |
| Text field | `Ui.field(key, text, change, hint, password, enabled)` | One line to type in. In a row it fills. |
| Web page | `Ui.web(key, url, on_event, javascript)` | A page of the network, with JavaScript off unless the last one is true. In a row or a column it fills. |

`look` is `Ui.Look.Body`, `Title` or `Note`. `align` is `Ui.Align.Start`,
`Middle` or `End`. `tone` is `Ui.Tone.Strong` or `Quiet`. A widget with
`enabled` false is shown disabled and says nothing.

![The list of widgets: text, button, toggle, checkbox, choice and text field, each with a short note and an Open button.](components.webp) ![The button screen: a wide button, a row of four choices, a strong and a quiet button, and switches for enabled and wide.](button.webp) ![A form with a name, a hidden password, a choice of three sizes, a volume slider, a switch and two buttons.](form.webp)

The three screens above come from the storybook,
[`fixtures/android/storybook.agc`](https://github.com/agentica-lang/agentica-micro/blob/main/fixtures/android/storybook.agc):
a page for each widget with the live widget, controls for its options and the
last messages that `update` got. Open it from the "Widgets" row of the demo
hub, which `just android-run` starts when it has no program, or as an app of
its own:

```sh
just android-run fixtures/android/storybook.agcb
```

A bound `Ui.text` or `Ui.progress` needs its type when it is not an argument,
such as `title: Node[Msg] = Ui.text("Hi")`. A `Ui.button` or a widget with a
`change` function gets it from its message.

### Values

A widget with a value (toggle, checkbox, choice, slider, field) takes a
`change` function. It gets the new value and gives a message, so a value goes
back to the model like a press: `->(on) { Msg.Show(on) }`. `update` puts it in
the model, and `view` shows the value of the model.

So the model decides. A widget shows the value of the model once the app has
answered all that the user did with it. Text typed fast is never lost, and an
app may refuse a value: `update` gives the model back as it was, and the widget
goes back to the old value. In the form below, a name of more than 8
characters is refused.

A field has a key, and two fields have two keys. The field keeps its focus and
the keyboard while it is in the same place of the tree, so a text above it that
comes and goes, such as an error, should be there also when it is empty. With
`password` true the characters are hidden; the form shows them while its
switch is on. A field holds 8,000 characters at most, and `change` gets the
whole text after each change.

```agentica
import Ui from "boards/android/ui"
import {Node} from "boards/android/ui"

MAX_NAME = 8

enum Msg
  Name(String)
  Pass(String)
  Show(Bool)
  Size(Int)
  Volume(Float)
  Send
end

struct Model
  name: String = ""
  pass: String = ""
  show: Bool = false
  size: Int = 1
  volume: Float = 5.0
  sent: Int = 0
end

def update(model: Model, msg: Msg) -> Ui.Step[Model, Msg]
  after = changed(model, msg)
  Ui.Step(model: after)
end

def changed(model: Model, msg: Msg) -> Model
  case msg
    Msg.Name(name) if name.length <= MAX_NAME -> model.with(name: name)
    Msg.Name(_) -> model
    Msg.Pass(pass) -> model.with(pass: pass)
    Msg.Show(show) -> model.with(show: show)
    Msg.Size(size) -> model.with(size: size)
    Msg.Volume(volume) -> model.with(volume: volume)
    Msg.Send -> model.with(sent: model.sent + 1)
  end
end

def view(model: Model) -> Node[Msg]
  name = Ui.field("name", model.name, ->(text) { Msg.Name(text) }, "Name")
  hide = not model.show
  pass = Ui.field("pass", model.pass, ->(t) { Msg.Pass(t) }, "Password", hide)
  show = Ui.toggle("Show", model.show, ->(on) { Msg.Show(on) })
  sizes = Ui.choice(["S", "M", "L"], model.size, ->(i) { Msg.Size(i) })
  volume = Ui.slider(model.volume, 0.0, 10.0, ->(v) { Msg.Volume(v) })
  sent: Node[Msg] = Ui.text("Sent #{model.sent} times", Ui.Look.Note)
  Node.Scroll(
    "form",
    Node.Box(
      Node.Col([
        name,
        pass,
        show,
        sizes,
        Node.Row([Ui.text("Volume"), volume]),
        Ui.progress(model.volume / 10.0),
        Ui.button("Send", Msg.Send),
        sent,
      ]),
    ),
  )
end

def main() -> Void
  app = Ui.App(model: Model(), update: &update, view: &view)
  _ = Ui.run(app).unwrap!
end
```

## Ticks

`subscriptions` of `Ui.App` is a function of the model that lists what the app
listens to, and is asked again after each draw, so each one can start and stop
with the model. With `Ui.Sub.Tick(ms, msg)`, `msg` comes to `update` every `ms`
milliseconds (10 or more). With `Ui.Sub.Sensors(change)`, `change` makes a
message of each reading of the accelerometer and the gyroscope.

A tick says "now", not how much time went by: it may come late, and none come
while the app is hidden, nor are they made up later. To measure time, read
`Time.monotonic_ms()` and let the tick only bring the next draw. A short period
also makes many trees, and a button held through more than 64 of them says
nothing. This stopwatch keeps when it started and what it had, and counts only
while its switch is on:

```agentica
import Ui from "boards/android/ui"
import {Node} from "boards/android/ui"

TICK_MS = 100

enum Msg
  Tick
  Run(Bool)
  Reset
end

# `before` is what was counted until the last start, `now` the clock at the
# last message.
struct Model
  running: Bool = false
  started: Int = 0
  before: Int = 0
  now: Int = 0
end

def elapsed(model: Model) -> Int
  return model.before if not model.running

  model.before + model.now - model.started
end

def update(model: Model, msg: Msg) -> Ui.Step[Model, Msg]
  now = Time.monotonic_ms()
  ticked = model.with(now: now)
  after = case msg
    Msg.Tick -> ticked
    Msg.Run(on) if on -> ticked.with(running: true, started: now)
    Msg.Run(_) -> ticked.with(running: false, before: elapsed(ticked))
    Msg.Reset -> Model()
  end

  Ui.Step(model: after)
end

def subscriptions(model: Model) -> List[Ui.Sub[Msg]]
  return [Ui.Sub.Tick(TICK_MS, Msg.Tick)] if model.running

  []
end

def view(model: Model) -> Node[Msg]
  tenths = elapsed(model) / 100
  time = "#{tenths / 10}.#{tenths % 10} s"
  shown: Node[Msg] = Ui.text(time, Ui.Look.Title, Ui.Align.Middle)
  run = Ui.toggle("Running", model.running, ->(on) { Msg.Run(on) })
  Node.Box(Node.Col([shown, run, Ui.button("Reset", Msg.Reset)]))
end

def main() -> Void
  start = Model()
  subs = some(&subscriptions)
  app = Ui.App(model: start, update: &update, view: &view, subscriptions: subs)
  _ = Ui.run(app).unwrap!
end
```

## The phone

These commands of the kit go in the `cmds` of a step, and give a message back
when they have run:

| Command | What it does |
| --- | --- |
| `Ui.open_url(url, done)` | Opens a link, in the browser or in the app that takes it |
| `Ui.share_text(text, done)` | Lets the user share a text with another app |
| `Ui.set_clipboard(text, done)` | Puts a text on the clipboard |
| `Ui.clipboard(change)` | Gives the text of the clipboard, or `none` |
| `Ui.vibrate(ms, done)` | Vibrates |

A program that draws with `Canvas` calls the module `Phone`, which has their
limits too
([`boards/android/phone.agc`](https://github.com/agentica-lang/agentica-micro/blob/main/boards/android/phone.agc)).
There the sensors come as `Event.Sensor`, and the module `Gamepad` reads game
controllers ([below](#game-controllers)).

A program of the kit can call `Phone.language()` too: the language that the user
wants, as a tag such as `pt-BR`. Call it again to see a change.

## Canvas

For a drawing or a game, skip the kit and use `Canvas`. A frame starts empty:
draw all of it, then `Canvas.present()`. It returns at once unless the frame
before still waits for the screen, so move things by the clock
(`Time.monotonic_ns()`) and not by a step for each frame. After
`Canvas.present_waits(true)` it waits until the screen has taken the frame it
was given, which shows a touch sooner when a frame takes little to draw.
Positions and sizes are in dp from the top left corner, and colors are
`0xAARRGGBB`. `Canvas.width()` and `Canvas.height()` give the size. The shapes:

| Call | What it draws |
| --- | --- |
| `Canvas.clear(color)` | Fills the screen and drops what the frame had. |
| `Canvas.rect(x, y, w, h, radius, color)` | A filled rectangle with round corners. |
| `Canvas.circle(x, y, radius, color)` | A filled circle. |
| `Canvas.line(x1, y1, x2, y2, width, color)` | A line with round ends. |
| `Canvas.polygon(points, color)` | A filled polygon through `x1, y1, x2, y2...`, 3 points or more. |
| `Canvas.text(x, y, size, anchor, color, text)` | One line on the baseline `y`; `anchor` is where `x` falls in it: 0.0 start, 0.5 middle, 1.0 end. |
| `Canvas.sprite(image, x, y, w, h)` | An image over the rectangle, with sharp pixels; a negative `w` mirrors it. |
| `Canvas.sprite_atlas(image, x, y, w, h, src_x, src_y, src_w, src_h, rotation, tint)` | Part of the image over the rectangle, turned by `rotation` degrees and multiplied by the tint `0xAARRGGBB` (`0xFFFFFFFF` is the image as it is). |
| `Canvas.cell(sheet, index, x, y, scale, turn, tint)` | A cell of a sheet by its number, from 0, at the point; a negative `scale` mirrors it. An index out of the sheet draws nothing. |

`Canvas.sheet(image, columns, cell, inset, size, foot)` describes once an image
with many square cells, such as the steps of a walk or the tiles of a map:
`cell` pixels a side, drawn `size` dp a side, with `foot` the part of it above
the point (0.5 for its middle). A cell then costs the program less than
`sprite_atlas`, which matters with hundreds of them.

What stays the same from one frame to the next, such as a map, needs no call for
each part. Record it once, and draw it moved and scaled:

```agentica
Canvas.record()
draw_map()
map = Canvas.keep()

# In each frame:
Canvas.layer(map, -camera_x, -camera_y, 1.0)
```

### Images

`Canvas.image(columns, pixels, palette)` makes an image from `Bytes`, in rows
of `columns` pixels from the top left one. Each pixel is the place of its color
in the palette, and `0x00000000` is a clear one. However many pixels it has, an
image is drawn as one shape:

```agentica
import {Canvas, Event} from "boards/android/canvas"

COLORS = [0x00000000, 0xFF4ADE80, 0xFF14141F]
JELLY = [
  0, 0, 1, 1, 1, 0, 0,
  0, 1, 1, 1, 1, 1, 0,
  1, 2, 1, 1, 2, 1, 1,
  1, 1, 1, 1, 1, 1, 1,
  1, 0, 1, 0, 1, 0, 1,
]

def main() -> Void
  jelly = Canvas.image(7, Bytes.from_list(JELLY).unwrap!, COLORS)
  Canvas.clear(0xFF05050C)
  Canvas.sprite(jelly, 40.0, 80.0, 140.0, 100.0)
  Canvas.sprite(jelly, 220.0, 80.0, -140.0, 100.0)
  Canvas.present()
  while Canvas.event() != Event.Back
    Canvas.wait(1000)
  end
end
```

`Canvas.load(name)` makes one from a PNG in the folder
[`assets`](#name-icon-and-files). The package
[`tilemap`](https://github.com/agentica-lang/game-kit/tree/main/packages/tilemap)
has helpers for a map of tiles over such an image.

Make a sprite once and keep it. For a picture whose pixels change, such as a
fire or a small screen, make the image again for each frame: an image goes away
when the program drops it and no frame shows it. A shooter with sprites and a
fire is
[`fixtures/android/arcade.agc`](https://github.com/agentica-lang/agentica-micro/blob/main/fixtures/android/arcade.agc).

### Input

A program that draws only when something changes waits for input with
`Canvas.wait(ms)`, then reads one event with `Canvas.event()`. The events are
`Down`, `Move` and `Up` with the id of a finger and its position, `Back`,
`Resize` (the size changed, such as when the keyboard opens), the typed `Text`,
`Backspace` and `Enter`, and `Idle` when there is none. This program puts a dot
where a finger touches, and keeps the newest 5,000:

```agentica
import {Canvas, Event} from "boards/android/canvas"

BACKGROUND = 0xFF0E0E14
DOT = 0xFF22D3EE
WHITE = 0xFFFFFFFF
RADIUS = 24.0
MAX_DOTS = 5000

struct Dot
  x: Float
  y: Float
end

def draw(dots: List[Dot]) -> Void
  Canvas.clear(BACKGROUND)
  for dot in dots
    Canvas.circle(dot.x, dot.y, RADIUS, DOT)
  end

  Canvas.text(16.0, 32.0, 16.0, 0.0, WHITE, "#{dots.size} dots")
  Canvas.present()
end

def added(dots: List[Dot], x: Float, y: Float) -> List[Dot]
  all = dots.push(Dot(x: x, y: y))
  all.drop((all.size - MAX_DOTS).clamp(0, all.size))
end

def main() -> Void
  dots: List[Dot] = []
  draw(dots)
  while true
    Canvas.wait(1000)
    case Canvas.event()
      Event.Down(_, x, y) ->
        dots = added(dots, x, y)
        draw(dots)
      Event.Move(_, x, y) ->
        dots = added(dots, x, y)
        draw(dots)
      Event.Resize -> draw(dots)
      Event.Back -> return
      _ -> next
    end
  end
end
```

### The keyboard

`AndroidCanvas.keyboard(true)` shows the phone's keyboard, and `false` hides it.
What the user types comes as events: `Text` is put at the cursor, and
`Backspace` removes the character before it. While the keyboard is open,
`Canvas.height()` ends above it. A tap opens the keyboard here, and `Enter`
prints the line to the log:

```agentica
import {Canvas, Event} from "boards/android/canvas"
import {AndroidCanvas as Android} from "pkg/canvas-android/canvas"

BACKGROUND = 0xFF0E0E14
WHITE = 0xFFFFFFFF

def draw(text: String) -> Void
  Canvas.clear(BACKGROUND)
  Canvas.text(16.0, 48.0, 22.0, 0.0, WHITE, "#{text}|")
  Canvas.present()
end

def main() -> Void
  text = ""
  draw(text)
  while true
    Canvas.wait(1000)
    case Canvas.event()
      Event.Up(_, x, _) ->
        if x >= 0.0
          Android.keyboard(true)
        end
      Event.Text(more) ->
        text = "#{text}#{more}"
        draw(text)
      Event.Backspace ->
        text = text.slice(0, (text.length - 1).clamp(0, text.length))
        draw(text)
      Event.Enter ->
        puts(text)
        Android.keyboard(false)
      Event.Back -> return
      _ -> next
    end
  end
end
```

`Up(id, -1.0, -1.0)` is a touch that the system took away, such as by a gesture;
the program above skips it with `x >= 0.0`.

A keyboard cannot move the cursor or select: its arrows and its swipe over the
space bar do nothing. The calls of any screen are described in
[`canvas/src/canvas.agc`](https://github.com/agentica-lang/agentica-micro/blob/main/canvas/src/canvas.agc),
those of Android alone in
[`canvas-android/src/canvas.agc`](https://github.com/agentica-lang/agentica-micro/blob/main/canvas-android/src/canvas.agc),
and a longer typing program is
[`fixtures/android/typing.agc`](https://github.com/agentica-lang/agentica-micro/blob/main/fixtures/android/typing.agc).

### Game controllers

`Gamepad` reads up to four controllers, by USB or Bluetooth, each in a place
from 0 to 3. It says how they are now, and gives no event, so read it at each
frame:

```agentica
import {Canvas, Event} from "boards/android/canvas"
import {Gamepad} from "boards/android/gamepad"

SOUTH = 1

def main() -> Void
  x = 200.0
  before = 0
  while Canvas.event() != Event.Back
    x += Gamepad.axis(0, 0) * 4.0
    buttons = Gamepad.buttons(0)
    if buttons.bit_and(SOUTH) != 0 && before.bit_and(SOUTH) == 0
      x = 200.0
    end

    before = buttons
    Canvas.clear(0xFF0E0E14)
    Canvas.circle(x, 200.0, 24.0, 0xFF22D3EE)
    Canvas.present()
    Canvas.wait(16)
  end
end
```

While a program draws, a button of a controller never comes as `Event.Back`. On a
screen of the kit it also moves over the widgets and presses them.

The value of each button and the number of each axis are in
[`boards/android/gamepad.agc`](https://github.com/agentica-lang/agentica-micro/blob/main/boards/android/gamepad.agc).

## Vulkan and 3D

`AndroidCanvas.vulkan(true)` asks for the GPU at run time, and answers whether
this phone can draw the frames that way. Without Vulkan, the painter in Java
draws them as before, so the same program runs on both. The painter also draws,
whole, a frame that Vulkan does not take, such as a tree of widgets, and Vulkan
draws the next one again.

`Scene` draws simple 3D with Vulkan, under what `Canvas` draws in the same
frame. A program makes meshes from bytes, sets a camera and a light, and draws
the meshes, also joined to one another. `Scene.available()` says whether a frame
shows them. [A web page](../browser.md) draws them too. The calls and the bytes of a mesh are in
[`boards/android/scene.agc`](https://github.com/agentica-lang/agentica-micro/blob/main/boards/android/scene.agc),
and a program that uses them is
[`fixtures/android/scene.agc`](https://github.com/agentica-lang/agentica-micro/blob/main/fixtures/android/scene.agc).

## Storage and sound

- `Store`
  ([`boards/android/store.agc`](https://github.com/agentica-lang/agentica-micro/blob/main/boards/android/store.agc)):
  values kept between runs, private files of the app, and the files of `assets`
  as bytes.
- `Sound`
  ([`boards/android/sound.agc`](https://github.com/agentica-lang/agentica-micro/blob/main/boards/android/sound.agc)):
  short effects from `assets`, mixed together, and one track of music, once or
  repeated. Both pause with the app.

## Network

### TCP

An Android program can open TCP connections and listen for them with the
Agentica `TCP` module. This program connects to a web server, sends a
plain HTTP request and prints the first response line to the app log.

```agentica
def main() -> Void
  socket = TCP.connect("example.com", 80, 5000).unwrap!
  TCP.send(socket, "HEAD / HTTP/1.0\r\nHost: example.com\r\n\r\n", 5000).unwrap!
  puts(TCP.read_line(socket, 5000).unwrap!)
  TCP.close(socket)
end
```

### TLS

An Android program can connect over TLS with `TLS.client_context`,
`TLS.connect` and `TLS.alpn`, using the system trust store (`ca_file`,
`cert_file` and `key_file` must be empty). This example sends an HTTPS GET
request to `example.com` and prints the status line and a response header:

```agentica
def main() -> Void
  ctx = TLS.client_context(TLS.ClientOptions(alpn: ["http/1.1"])).unwrap!
  socket = TLS.connect("example.com", 443, ctx, 5000).unwrap!
  TCP.send(socket, "GET / HTTP/1.1\r\nHost: example.com\r\nConnection: close\r\n\r\n", 5000).unwrap!
  puts(TCP.read_line(socket, 5000).unwrap!)
  puts(TCP.read_line(socket, 5000).unwrap!)
  TCP.close(socket)
end
```

`std/http` works on Android for both `http://` and `https://` requests:

```agentica
import HTTP from "std/http"

def main() -> Void
  response = HTTP.get_response("https://example.com/").unwrap!
  puts(response.status.to_s)
  puts(HTTP.text(response.body, response.headers).unwrap!)
end
```

## Link

Android programs can run several VMs on separate threads with
[`Link`](../getting-started.md#using-several-cores) (`boards/link/link.agc`),
so heavy work does not stall drawing:

```agentica
enum Message
  Work(Int)
  Done(Int)
end

host module Link
  resource Peer
  def cores() -> Int
  def start(args: List[String], room: Int) -> Result[Peer]
  def parent() -> Optional[Peer]
  def send(peer: Peer, message: Message, timeout_ms: Int) -> Result[Void]
  def recv(peer: Peer, timeout_ms: Int) -> Result[Message]
end

def main() -> Void
  case Link.parent()
    some(parent) ->
      case Link.recv(parent, 5000)
        ok(Message.Work(n)) -> _ = Link.send(parent, Message.Done(n * n), 5000)
        _ -> return
      end
    none ->
      peer = Link.start([], 1024).unwrap!
      Link.send(peer, Message.Work(7), 5000).unwrap!
      puts(Link.recv(peer, 5000).unwrap!)
  end
end
```

- Up to 16 VMs can run at once (including retained ended peers). Each VM has
  its own 256 MiB heap budget, so N VMs can use up to N x 256 MiB plus pipe
  buffers.
- Only the first VM has the screen, `Store`, `Sound`, `Phone`, `Gamepad`, `TCP`
  and `TLS`.
  A child VM has `Link`, the clock, the log and its own heap. There a call of
  `Canvas` fails with `RUNTIME-HOST`, and one of `TCP` or `TLS` with
  `RUNTIME-UNSUPPORTED-BUILTIN`.
- When the app is hidden, children pause at their next turn; when the first VM
  ends or fails, children are stopped and joined before the next run starts.
- A child failure goes to the Android log and gives `link.crashed` to its
  parent without showing on the screen.

## Logs and profiles

`puts`, errors and `IO.warn` go to the Android log. Read them with
`adb logcat -s agentica`. A program that fails shows its diagnostic on the
screen.

`just profile-android counter.agcb` builds the app, opens it on the phone and
prints what each of its VMs did in 10 seconds: the functions, opcodes and
builtins where the time goes. The files stay in `target/android/profile`.

## An app for a store

Google Play takes a new app as an app bundle, signed with a key of yours.
`just android-bundle` builds the app and then
`target/android/agentica-micro.aab` from it. Its first run downloads
[bundletool](https://github.com/google/bundletool). The bundle also has the
names of the functions of the VM, which Google Play shows in its crash reports
and does not send to phones.

Make the key once, and keep it and its password out of the repository:

```sh
mkdir -p ~/keys
keytool -genkeypair -keystore ~/keys/upload.p12 -alias upload \
  -keyalg RSA -keysize 4096 -validity 10000
```

Then, for each upload, with a higher version code:

```sh
read -rs MICRO_APP_KEY_PASS && export MICRO_APP_KEY_PASS
export MICRO_APP_KEY=~/keys/upload.p12 MICRO_APP_KEY_ALIAS=upload
export MICRO_APP_ID=com.example.counter MICRO_APP_LABEL="Counter" MICRO_APP_RES=res
MICRO_APP_VERSION_CODE=2 MICRO_APP_VERSION=1.1.0 just android-bundle counter.agcb
```

| Setting | Without it | What it is |
| --- | --- | --- |
| `MICRO_APP_VERSION_CODE` | 1 | A number up to 2100000000, higher in each upload |
| `MICRO_APP_VERSION` | the version of the VM | The version that people see |
| `MICRO_APP_KEY` | the debug key, which a store refuses | The key store; a relative path starts as that of `MICRO_APP_RES` |
| `MICRO_APP_KEY_ALIAS` | | The name of the key in it |
| `MICRO_APP_KEY_PASS` | | The password of the key store, and of the key |
| `MICRO_APP_INTERNET` | `yes` | `no` leaves out the permission: `TCP` and web pages then fail with an error |
| `MICRO_APP_ORIENTATION` | `any` | `landscape` or `portrait` keeps the app that way, either side up; a tablet with Android 16 can ignore it, but not for a game |
| `MICRO_APP_CATEGORY` | | `game` marks the app as a game |

A phone refuses an app over one with the same id and another key: remove that
one first, and its `Store` goes with it.

## Limits

- One program per app.
- A tree has at most 2,000 widgets, 256 KiB of text and 14 levels; past that
  the program ends with `RUNTIME-HOST`.
- A press says nothing when no button is in that place any more, or after 64
  new trees while the finger was down. A slider held still for so long says
  nothing more until the finger is down again.
- The VM is the same as on the other targets: the `core` profile, with no
  files or processes (see [Compatibility](../compatibility.md)), and a
  heap of 256 MiB at most, then `RUNTIME-HEAP-LIMIT`.
- One task draws, and one task waits in `Canvas.wait`; another one gets
  `RUNTIME-HOST`.
- A frame holds about 37,000 lines, 52,000 circles or about 18,000 sprites.
- Draw many sprites from few images: on a phone of 2018, a frame with 2,000
  different small images takes some 0.12 seconds, and one with 2,000 sprites of
  3 images 0.05.
- An image has 1 to 2,048 pixels a side, and one of `Canvas.image` at most 256
  colors. The images take 17 MiB at most at a time (4 bytes for a pixel and 256
  for an image); past that the call gets `RUNTIME-HOST`. An image made again for
  each frame needs room next to the one on the screen and the one of the frame
  that waits for it. Android 8 smooths the pixels of an image.
- At most 256 input events wait to be read; the oldest `Move` goes first.
