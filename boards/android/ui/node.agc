## The parts of a screen. Each one is a View of Android.

enum Align
  Start
  Middle
  End
end

enum Look
  Body
  Title
  Note
end

enum Tone
  Strong
  Quiet
end

## What a `Web` page says: it loaded, its script posted a message, the title it had when it loaded, or the page
## itself failed (it could not load, or it lost its renderer). `Failed` is that last one: the url and what went
## wrong, for a load failure of the page itself (no network, say); a page that loads with an error status still
## says `Loaded` and its `Title` when it has one (a page without a title never sends one). The other three carry
## one text.
enum WebEvent
  Loaded(String)
  Failed(String, String)
  Message(String)
  Title(String)
end

## What a motion sensor says (`Sub.Sensors`): the accelerometer, in m/s²
## including gravity, or the gyroscope, in rad/s. The three numbers are
## the phone's x, y and z axes.
enum Reading
  Accel(Float, Float, Float)
  Gyro(Float, Float, Float)
end

## `Msg` is what the app's `update` gets. The parts that hold others are written as they are here, `Node.Col([...])`,
## and the rest with the functions below. They are no functions because the checker passes the type of a tree down
## through a variant and not through a generic function, where `[Ui.text("a"), ...]` fails.
enum Node[Msg]
  ## Children side by side, in the middle of the row's height, each as wide as it needs. Where they do not fit the
  ## last ones get less, or nothing: put a `Fill` around the one that gives way, such as a long text.
  Row(List[Node[Msg]])
  ## Children one under another, each with the whole width.
  Col(List[Node[Msg]])
  ## A child on a panel.
  Box(Node[Msg])
  ## A child of a row or a column that takes the room the others leave. Several of them share it.
  Fill(Node[Msg])
  ## Free room that fills.
  Spacer
  ## A child that may be higher than its room; in a row or a column it fills, with no `Fill` around it. With
  ## another key it is another one, that starts at its top.
  Scroll(String, Node[Msg])
  Text(String, Look, Align)
  Button(String, Msg, Tone, Bool)
  Toggle(String, Bool, Fn[Bool, Msg], Bool)
  Checkbox(String, Bool, Fn[Bool, Msg], Bool)
  Choice(List[String], Int, Fn[Int, Msg], Bool)
  Slider(Float, Float, Float, Fn[Float, Msg], Bool)
  Progress(Float)
  ## Key, text, hint, change, password, enabled.
  Field(String, String, String, Fn[String, Msg], Bool, Bool)
  ## Key, url, event, javascript.
  Web(String, String, Fn[WebEvent, Msg], Bool)
end

## One line, cut with "…" where it does not fit.
def text[Msg](text: String, look: Look = Look.Body, align: Align = Align.Start) -> Node[Msg]
  Node.Text(text, look, align)
end

def button[Msg](label: String, msg: Msg, tone: Tone = Tone.Strong, enabled: Bool = true) -> Node[Msg]
  Node.Button(label, msg, tone, enabled)
end

## A switch; `change` gets the new value.
def toggle[Msg](label: String, on: Bool, change: Fn[Bool, Msg], enabled: Bool = true) -> Node[Msg]
  Node.Toggle(label, on, change, enabled)
end

def checkbox[Msg](label: String, on: Bool, change: Fn[Bool, Msg], enabled: Bool = true) -> Node[Msg]
  Node.Checkbox(label, on, change, enabled)
end

## One of some options: up to 4 side by side, more as a list. `change` gets the index of the one picked. A `selected`
## outside them marks none.
def choice[Msg](options: List[String], selected: Int, change: Fn[Int, Msg], enabled: Bool = true) -> Node[Msg]
  Node.Choice(options, selected, change, enabled)
end

## A number from `low` to `high` in 1,000 steps; `change` gets each new one while the finger moves. With `high` not
## above `low` it does not move. In a row it fills.
def slider[Msg](value: Float, low: Float, high: Float, change: Fn[Float, Msg], enabled: Bool = true) -> Node[Msg]
  Node.Slider(value, low, high, change, enabled)
end

## How much is done, from 0.0 to 1.0. In a row it fills.
def progress[Msg](done: Float) -> Node[Msg] = Node.Progress(done)

## One line to type in, of 8,000 characters at most; `change` gets the whole text after each change. Another key is
## another field, so two fields have two keys. In a row it fills. The field keeps its focus and the keyboard while it is
## in the same place of the tree: a text above it that comes and goes, such as an error, is there also when it is empty.
def field[Msg](
  key: String,
  text: String,
  change: Fn[String, Msg],
  hint: String = "",
  password: Bool = false,
  enabled: Bool = true,
) -> Node[Msg]
  Node.Field(key, text, hint, change, password, enabled)
end

## One web page at `url`; `on_event` gets each `WebEvent` it gives. Another key is another web view, the same key
## with another url loads that url, and the same key and url never reload on a redraw. An empty url loads
## nothing, and taking a url away discards the page with its history and scripts; another url after that starts
## fresh. In a row or a column it fills. The phone's back button goes to the page while it can go back and has
## the focus (it gets it when tapped); otherwise it is the app's back.
##
## Security by default: JavaScript is off unless `javascript` is true. Only then may the page run JavaScript, use
## DOM storage (of no use without JavaScript) and call `Agentica.postMessage(text)` to send a `Message`. File and
## content access stay off and mixed content is never allowed, with the flag either way. A navigation the page
## makes by itself (a tapped link, a script) may only load http, https, data or about; any other scheme is
## blocked. A loaded page that may call the bridge can post any text, so take a `Message` as input from the web,
## like typed text.
##
## While JavaScript is on, the bridge is there for the page and its frames, across navigations the page makes by
## itself (a tapped link included), until the view goes or the flag turns off. Turning it on does not run the
## scripts of a page already shown; they run when a url loads. Posts wait their turn, at most 64 deep; a post
## past a full queue is dropped, not queued.
def web[Msg](key: String, url: String, on_event: Fn[WebEvent, Msg], javascript: Bool = false) -> Node[Msg]
  Node.Web(key, url, on_event, javascript)
end
