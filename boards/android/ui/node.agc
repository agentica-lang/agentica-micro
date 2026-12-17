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
