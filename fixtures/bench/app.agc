# An app: messages change a model of records, and a view of each model is made
# as a tree of nodes and then text.
struct Item
  id: Int
  title: String
  group: String
  price: Int
  count: Int
  done: Bool
end

struct Model
  items: List[Item]
  filter: String
  edits: Int
end

enum Msg
  Toggle(Int)
  Add(Int, Int)
  Show(String)
end

enum Node
  Text(String)
  Row(List[Node])
  Column(List[Node])
end

def edited(item: Item, id: Int, edit: Fn[Item, Item]) -> Item
  if item.id != id
    return item
  end
  edit.call(item)
end

def change(model: Model, id: Int, edit: Fn[Item, Item]) -> Model
  items = model.items.map do |item| edited(item, id, edit) end
  model.with(items: items, edits: model.edits + 1)
end

def update(model: Model, msg: Msg) -> Model
  case msg
    Msg.Toggle(id) -> change(model, id) do |item| item.with(done: !item.done) end
    Msg.Add(id, n) -> change(model, id) do |item| item.with(count: item.count + n) end
    Msg.Show(group) -> model.with(filter: group)
  end
end

def row(item: Item) -> Node
  mark = "-"
  if item.done
    mark = "x"
  end
  Node.Row([Node.Text(mark), Node.Text(item.title), Node.Text("#{item.count * item.price}")])
end

def totals(items: List[Item]) -> Map[String, Int]
  sums: Map[String, Int] = {}
  for item in items
    sums = sums.put(item.group, sums.get(item.group, 0) + item.count * item.price)
  end
  sums
end

def view(model: Model) -> Node
  shown = model.items.filter do |item|
    model.filter == "all" || item.group == model.filter
  end
  sums = totals(model.items)
  rows = shown.map do |item| row(item) end
  heads = sums.keys.map do |group| Node.Text("#{group}: #{sums[group]}") end
  Node.Column([Node.Row(heads), Node.Column(rows)])
end

def lines(nodes: List[Node]) -> List[String]
  nodes.map do |node| text(node) end
end

def text(node: Node) -> String
  case node
    Node.Text(words) -> words
    Node.Row(nodes) -> lines(nodes).join(" ")
    Node.Column(nodes) -> lines(nodes).join("\n")
  end
end

def message(n: Int) -> Msg
  case n % 4
    0 -> Msg.Toggle(n * 7 % 40)
    1 -> Msg.Show(["all", "tools", "paper", "food"][n / 4 % 4])
    _ -> Msg.Add(n * 11 % 40, n % 3)
  end
end

def main() -> Void
  groups = ["tools", "paper", "food"]
  items = (0...40).map do |id|
    Item(id: id, title: "item #{id}", group: groups[id % 3], price: id % 9 + 1, count: 1, done: false)
  end
  model = Model(items: items, filter: "all", edits: 0)
  rounds = 20 * (System.args.size + 1)
  size = 0
  for n in 0...rounds
    model = update(model, message(n))
    size += text(view(model)).size
  end
  puts("app #{rounds}: #{size} #{model.edits}")
end
