struct Link
  child: Optional[Link]
end

struct Tree
  children: List[Tree]
end

host module Board
  def links(x: Link) -> Link
  def trees(x: Tree) -> Tree
end

def main() -> Void
  link = Link(child: none)
  tree = Tree(children: [])
  i = 0
  while i < 100000
    link = Link(child: some(link))
    tree = Tree(children: [tree])
    i = i + 1
  end
  puts(Board.links(link) == link)
  puts(Board.trees(tree) == tree)
end
