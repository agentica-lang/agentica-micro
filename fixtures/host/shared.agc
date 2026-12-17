# A small value that is 2^40 values once it is flat.

struct Tree
  parts: List[Tree]
end

host module Board
  def echo(message: Tree) -> Tree
end

def main() -> Void
  tree = Tree(parts: [])
  for _ in 0...40
    tree = Tree(parts: [tree, tree])
  end
  puts(Board.echo(tree).parts.length)
end
