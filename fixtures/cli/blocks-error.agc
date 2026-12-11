def check(x: Int) -> Int = 10 / x

def deeper(n: Int) -> Int
  if n == 0
    return 0
  end
  [n].map { |x| deeper(x - 1) + 1 }.at(0)
end

def main() -> Void
  puts([5, 2, 1, 0, 4].map { |x| check(x) }.inspect)
end
