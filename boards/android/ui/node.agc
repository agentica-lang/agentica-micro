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
  ## Children side by side, in the middle of the row's height. Where they do not fit, the widest give way first.
  Row(List[Node[Msg]])
  ## Children one under another, each with the whole width.
  Col(List[Node[Msg]])
  ## A child on a panel.
  Box(Node[Msg])
  ## Takes the room that is left in a row or a column.
  Spacer
  ## A child that may be higher than its room. With another key it is another one, that starts at its top.
  Scroll(String, Node[Msg])
  Text(String, Look, Align)
  Button(String, Msg, Tone, Bool)
end

## One line, cut with "…" where it does not fit.
def text[Msg](text: String, look: Look = Look.Body, align: Align = Align.Start) -> Node[Msg]
  Node.Text(text, look, align)
end

def button[Msg](label: String, msg: Msg, tone: Tone = Tone.Strong, enabled: Bool = true) -> Node[Msg]
  Node.Button(label, msg, tone, enabled)
end
