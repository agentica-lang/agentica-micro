# Lists of numbers: push, blocks, sort and a read of each item.
def main() -> Void
  rounds = System.args.size + 1
  total = 0
  for round in 0...rounds
    xs: List[Int] = []
    i = 0
    while i < 2000
      xs = xs.push((i * 7919 + round * 104729) % 10007)
      i += 1
    end
    evens = xs.filter do |x| x % 2 == 0 end
    squares = evens.map do |x| x * x end
    sum = squares.reduce(0) do |acc, x| acc + x end
    sorted = xs.sort
    j = 1
    while j < sorted.size
      sum += (sorted[j] - sorted[j - 1]) * j
      j += 1
    end
    total = (total + sum) % 1000000007
  end
  puts("lists #{rounds}: #{total}")
end
