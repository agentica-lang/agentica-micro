def deeper(n: Int) -> Int
  if n == 0
    return 0
  end
  [n].map { |x| deeper(x - 1) + 1 }.at(0)
end

def main() -> Void
  puts(deeper(4000))
  puts(deeper(6000))
end
