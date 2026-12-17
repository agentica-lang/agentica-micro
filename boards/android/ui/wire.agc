## A tree as the lines that `Tree.java` reads, each part before its children.

import {Canvas} from "../canvas"
import {Align, Look, Node, Tone} from "node"

## A line says all that shows: two equal lists are the same screen.
struct Line
  kind: Int
  flags: Int = 0
  value: Int = 0
  children: Int = 0
  texts: List[String] = []
end

## The number of a widget is its place in both lists.
struct Flat[Msg]
  lines: List[Line] = []
  nodes: List[Node[Msg]] = []
end

def flat[Msg](node: Node[Msg], before: Flat[Msg]) -> Flat[Msg]
  after = Flat(lines: before.lines.push(line_of(node)), nodes: before.nodes.push(node))
  for child in children_of(node)
    after = flat(child, after)
  end

  after
end

## Puts the tree on the screen and gives its version.
def send(lines: List[Line]) -> Int
  version = Canvas.tree()
  for line in lines
    Canvas.widget(line.kind, line.flags, line.value, line.children, line.texts)
  end

  Canvas.present()
  version
end

## What a press on `node` says.
def message[Msg](node: Node[Msg]) -> Optional[Msg]
  case node
    Node.Button(_, msg, _, _) -> some(msg)
    _ -> none
  end
end

private

# As in Tree.java and src/tree.rs.
ROW = 0
COL = 1
BOX = 2
SPACER = 3
SCROLL = 4
TEXT = 5
BUTTON = 6

# Flags.
ENABLED = 1
STRONG = 2
MIDDLE = 4
END = 8

def children_of[Msg](node: Node[Msg]) -> List[Node[Msg]]
  case node
    Node.Row(children) -> children
    Node.Col(children) -> children
    Node.Box(child) -> [child]
    Node.Scroll(_, child) -> [child]
    _ -> []
  end
end

def line_of[Msg](node: Node[Msg]) -> Line
  case node
    Node.Row(children) -> Line(kind: ROW, children: children.size)
    Node.Col(children) -> Line(kind: COL, children: children.size)
    Node.Box(_) -> Line(kind: BOX, children: 1)
    Node.Spacer -> Line(kind: SPACER)
    Node.Scroll(key, _) -> Line(kind: SCROLL, children: 1, texts: [key])
    Node.Text(text, look, align) -> Line(kind: TEXT, flags: gravity(align), value: number_of(look), texts: [text])
    Node.Button(label, _, tone, enabled) ->
      Line(kind: BUTTON, flags: flag(enabled, ENABLED) + flag(tone == Tone.Strong, STRONG), texts: [label])
  end
end

def flag(on: Bool, bit: Int) -> Int
  return bit if on

  0
end

def gravity(align: Align) -> Int
  case align
    Align.Start -> 0
    Align.Middle -> MIDDLE
    Align.End -> END
  end
end

def number_of(look: Look) -> Int
  case look
    Look.Body -> 0
    Look.Title -> 1
    Look.Note -> 2
  end
end
