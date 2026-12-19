import Ui from "../../boards/android/ui"
import {Node} from "../../boards/android/ui"

# Each component of the UI kit on a page of its own: the live component on
# top, controls for its options, and the last messages that `update` got.
# The hub opens it too (`open`).

LONG = "A label that goes on and on, much longer than any screen is wide, to see it cut"
WORDS = ["Save", LONG, "", "ñandú 😀 日本"]
WORD_NAMES = ["Short", "Long", "Empty", "ñ 😀"]
LOOKS = [Ui.Look.Body, Ui.Look.Title, Ui.Look.Note]
ALIGNS = [Ui.Align.Start, Ui.Align.Middle, Ui.Align.End]
TONES = [Ui.Tone.Strong, Ui.Tone.Quiet]
COUNTS = [2, 3, 12, 0]
HIGHS = [1.0, 100.0, 0.0]
LINES = [3, 60]
MAX_LOG = 6
# The web page's urls: a real page without JavaScript, a data page whose script
# posts a message (it needs the JavaScript toggle on before it loads), and one
# that fails to load.
SITES = [
  "https://example.com/",
  "data:text/html,%3Ch1%3EEcho%3C/h1%3E%3Cscript%3EAgentica.postMessage('hello%20from%20the%20page')%3C/script%3E",
  "https://this-domain-does-not-exist.invalid/",
]

STORIES = [
  Story(page: Page.Text, name: "Text", hint: "one line, cut where it does not fit"),
  Story(page: Page.Button, name: "Button", hint: "sends a message"),
  Story(page: Page.Toggle, name: "Toggle", hint: "a switch"),
  Story(page: Page.Checkbox, name: "Checkbox", hint: "a mark"),
  Story(page: Page.Choice, name: "Choice", hint: "one of a few"),
  Story(page: Page.Field, name: "Text field", hint: "one line to type in"),
  Story(page: Page.Form, name: "All together", hint: "a form"),
  Story(page: Page.Slider, name: "Slider", hint: "a number in a range"),
  Story(page: Page.Progress, name: "Progress", hint: "how much is done"),
  Story(page: Page.Layout, name: "Rows and boxes", hint: "who shrinks, who takes the room"),
  Story(page: Page.Scroll, name: "Scroll", hint: "a page longer than the screen"),
  Story(page: Page.Web, name: "Web", hint: "a web page; JavaScript only if asked"),
]

struct Story
  page: Page
  name: String
  hint: String
end

enum Page
  Home
  Text
  Button
  Toggle
  Checkbox
  Choice
  Field
  Form
  Slider
  Progress
  Layout
  Scroll
  Web
end

enum Msg
  Open(Page)
  Back
  Tapped
  Turned(Bool)
  Picked(Int)
  Moved(Float)
  Words(Int)
  Enabled(Bool)
  Wide(Bool)
  Style(Int)
  Place(Int)
  Range(Int)
  Typed(String)
  Secret(String)
  Web(Ui.WebEvent)
  Site(Int)
  Script(Bool)
  Clear
  Moving(Bool)
  Tick
end

struct Model
  page: Page = Page.Home
  words: Int = 0
  enabled: Bool = true
  wide: Bool = true
  style: Int = 0
  place: Int = 0
  range: Int = 0
  on: Bool = false
  picked: Int = 0
  value: Float = 0.5
  typed: String = ""
  secret: String = ""
  site: Int = 0
  script: Bool = false
  moving: Bool = false
  log: List[String] = []
end

def open() -> Void
  app = Ui.App(model: Model(), update: &update, view: &view, back: some(Msg.Back), subscriptions: some(&subscriptions))
  _ = Ui.run(app).unwrap!
end

def subscriptions(model: Model) -> List[Ui.Sub[Msg]]
  return [Ui.Sub.Tick(50, Msg.Tick)] if model.moving

  []
end

def update(model: Model, msg: Msg) -> Ui.Step[Model, Msg]
  case msg
    Msg.Back ->
      return Ui.Step(model: model, cmds: [Ui.Cmd.Quit]) if model.page == Page.Home

      Ui.Step(model: Model())
    Msg.Open(page) -> Ui.Step(model: Model(page: page))
    Msg.Tick -> Ui.Step(model: changed(model, msg))
    _ -> Ui.Step(model: changed(model, msg).with(log: noted(model.log, msg)))
  end
end

def noted(log: List[String], msg: Msg) -> List[String]
  line = case msg
    Msg.Secret(_) -> "Msg.Secret"
    _ -> "#{msg}"
  end

  ([line] + log).take(MAX_LOG)
end

def changed(model: Model, msg: Msg) -> Model
  case msg
    Msg.Turned(on) -> model.with(on: on)
    Msg.Picked(index) -> model.with(picked: index)
    Msg.Moved(value) -> model.with(value: value)
    Msg.Words(index) -> model.with(words: index)
    Msg.Enabled(on) -> model.with(enabled: on)
    Msg.Wide(on) -> model.with(wide: on)
    Msg.Style(index) -> model.with(style: index, picked: 0)
    Msg.Place(index) -> model.with(place: index)
    Msg.Range(index) -> model.with(range: index, value: 0.0)
    Msg.Typed(text) -> model.with(typed: ruled(model.style, text))
    Msg.Secret(text) -> model.with(secret: text)
    Msg.Clear -> model.with(typed: "", secret: "", on: false, value: 0.0, picked: 0)
    Msg.Moving(on) -> model.with(moving: on)
    Msg.Tick ->
      return model.with(value: 0.0) if model.value >= 1.0

      model.with(value: model.value + 0.01)
    Msg.Site(index) -> model.with(site: index)
    Msg.Script(on) -> model.with(script: on)
    Msg.Open(_), Msg.Back, Msg.Tapped, Msg.Web(_) -> model
  end
end

# What the field page does with what is typed.
def ruled(style: Int, text: String) -> String
  case style
    1 -> text.upcase
    2 -> text.chars.take(8).join("")
    _ -> text
  end
end

def view(model: Model) -> Node[Msg]
  if model.page == Page.Home
    return Node.Col([title("Widgets"), Node.Scroll("home", Node.Col(STORIES.map(&story_row)))])
  end

  name = ""
  for story in STORIES
    if story.page == model.page
      name = story.name
    end
  end

  options = controls(model)
  parts = [stage(model), log_box(model.log)]
  if not options.empty?
    parts = [stage(model), Node.Box(Node.Col(options)), log_box(model.log)]
  end

  # The long one goes under its controls.
  if model.page == Page.Scroll
    parts = [Node.Box(Node.Col(options)), log_box(model.log), stage(model)]
  end

  head: Node[Msg] = Node.Box(Node.Row([Ui.button("Back", Msg.Back, Ui.Tone.Quiet), Ui.text(name, Ui.Look.Title)]))
  Node.Col([head, Node.Scroll(name, Node.Col(parts))])
end

def title(text: String) -> Node[Msg] = Node.Box(Ui.text(text, Ui.Look.Title))

def story_row(story: Story) -> Node[Msg]
  words: Node[Msg] = Node.Col([Ui.text(story.name), Ui.text(story.hint, Ui.Look.Note)])
  Node.Box(Node.Row([Node.Fill(words), Ui.button("Open", Msg.Open(story.page), Ui.Tone.Quiet)]))
end

# The component, as wide as the page or as it needs.
def stage(model: Model) -> Node[Msg]
  live = component(model)
  if not model.wide
    live = Node.Row([live])
  end

  Node.Box(live)
end

def component(model: Model) -> Node[Msg]
  words = WORDS[model.words]
  case model.page
    Page.Text -> Ui.text(words, LOOKS[model.style], ALIGNS[model.place])
    Page.Button -> Ui.button(words, Msg.Tapped, TONES[model.style], model.enabled)
    Page.Toggle -> Ui.toggle(words, model.on, ->(on) { Msg.Turned(on) }, model.enabled)
    Page.Checkbox -> Ui.checkbox(words, model.on, ->(on) { Msg.Turned(on) }, model.enabled)
    Page.Choice ->
      options = (0...COUNTS[model.style]).map { |index| option(words, index) }
      Ui.choice(options, model.picked, ->(index) { Msg.Picked(index) }, model.enabled)
    Page.Slider -> Ui.slider(model.value, 0.0, HIGHS[model.range], ->(value) { Msg.Moved(value) }, model.enabled)
    Page.Progress -> Ui.progress(model.value)
    Page.Layout -> rows(words)
    Page.Field -> Ui.field("typed", model.typed, ->(text) { Msg.Typed(text) }, "Your name", false, model.enabled)
    Page.Form -> form(model)
    Page.Web -> Ui.web("story", SITES[model.site], ->(event) { Msg.Web(event) }, model.script)
    Page.Scroll, Page.Home -> Node.Col((0...LINES[model.style]).map(&line))
  end
end

def option(words: String, index: Int) -> String
  return "" if words == ""

  "#{words} #{index + 1}"
end

def line(index: Int) -> Node[Msg] = Ui.text("Line #{index + 1}")

def rows(words: String) -> Node[Msg]
  Node.Col([
    Node.Row([Ui.text("Left"), Node.Spacer, Ui.text("Right")]),
    Node.Row([Node.Fill(Ui.text(words)), Ui.button("Fixed", Msg.Tapped)]),
    Node.Row([Ui.text("Volume"), Ui.progress(0.7), Ui.text("70 %", Ui.Look.Note)]),
    Node.Box(Ui.text("A box in a box", Ui.Look.Body, Ui.Align.Middle)),
  ])
end

def form(model: Model) -> Node[Msg]
  ready = model.typed.length > 0 and model.secret.length >= 4
  Node.Col([
    Ui.field("name", model.typed, ->(text) { Msg.Typed(text) }, "Name"),
    Ui.field("secret", model.secret, ->(text) { Msg.Secret(text) }, "Password, 4 letters or more", true),
    Ui.choice(["Small", "Medium", "Large"], model.picked, ->(index) { Msg.Picked(index) }),
    Node.Row([Ui.text("Volume"), Ui.slider(model.value, 0.0, 10.0, ->(value) { Msg.Moved(value) })]),
    Ui.toggle("Tell me the news", model.on, ->(on) { Msg.Turned(on) }),
    Node.Row([
      Ui.button("Clear", Msg.Clear, Ui.Tone.Quiet),
      Node.Spacer,
      Ui.button("Send", Msg.Tapped, enabled: ready),
    ]),
  ])
end

def controls(model: Model) -> List[Node[Msg]]
  case model.page
    Page.Text -> [words_of(model), style(model, ["Body", "Title", "Note"]), places(model)]
    Page.Button -> [words_of(model), style(model, ["Strong", "Quiet"]), enabled(model), wide(model)]
    Page.Toggle, Page.Checkbox -> [words_of(model), enabled(model), wide(model)]
    Page.Choice -> [words_of(model), style(model, ["2", "3", "12", "None"]), enabled(model), wide(model)]
    Page.Slider -> [ranges(model), ends(HIGHS[model.range]), enabled(model)]
    Page.Progress ->
      [
        Ui.slider(model.value, 0.0, 1.0, ->(value) { Msg.Moved(value) }),
        ends(1.0),
        Ui.toggle("Moving", model.moving, ->(on) { Msg.Moving(on) }),
      ]
    Page.Field -> [style(model, ["As typed", "Capitals", "8 letters"]), Ui.button("Clear", Msg.Clear), enabled(model)]
    Page.Form -> []
    Page.Layout -> [words_of(model)]
    Page.Scroll -> [style(model, ["3 lines", "60 lines"])]
    Page.Web ->
      [
        Ui.choice(["Example", "JS echo", "Broken"], model.site, ->(index) { Msg.Site(index) }),
        Ui.toggle("JavaScript", model.script, ->(on) { Msg.Script(on) }),
      ]
    Page.Home -> []
  end
end

def words_of(model: Model) -> Node[Msg] = Ui.choice(WORD_NAMES, model.words, ->(index) { Msg.Words(index) })

def style(model: Model, names: List[String]) -> Node[Msg]
  Ui.choice(names, model.style, ->(index) { Msg.Style(index) })
end

def places(model: Model) -> Node[Msg]
  Ui.choice(["Start", "Middle", "End"], model.place, ->(index) { Msg.Place(index) })
end

def ranges(model: Model) -> Node[Msg]
  Ui.choice(["0 to 1", "0 to 100", "0 to 0"], model.range, ->(index) { Msg.Range(index) })
end

def ends(high: Float) -> Node[Msg]
  Node.Row([
    Ui.button("Lowest", Msg.Moved(0.0), Ui.Tone.Quiet),
    Ui.button("Middle", Msg.Moved(high / 2.0), Ui.Tone.Quiet),
    Ui.button("Highest", Msg.Moved(high), Ui.Tone.Quiet),
  ])
end

def enabled(model: Model) -> Node[Msg] = Ui.toggle("Enabled", model.enabled, ->(on) { Msg.Enabled(on) })

def wide(model: Model) -> Node[Msg] = Ui.toggle("As wide as the page", model.wide, ->(on) { Msg.Wide(on) })

def log_box(log: List[String]) -> Node[Msg]
  lines: List[Node[Msg]] = [Ui.text("Messages", Ui.Look.Note)]
  if log.empty?
    lines = lines.push(Ui.text("none yet", Ui.Look.Note))
  end

  Node.Box(Node.Col(lines + log.map(&log_line)))
end

def log_line(line: String) -> Node[Msg] = Ui.text(line)

def main() -> Void
  open()
end
