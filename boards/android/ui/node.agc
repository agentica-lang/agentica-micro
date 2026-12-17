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
  ## A child that may be higher than its room; in a row or a column it fills. With another key it is another one,
  ## that starts at its top.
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
