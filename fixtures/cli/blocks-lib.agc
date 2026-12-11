def twice(x: Int) -> Int = x * 2

def main() -> Void
  puts([1, 2, 3].map { |x| x + 1 }.inspect)
  puts([1, 2, 3, 4].filter { |x| x % 2 == 0 }.inspect)
  nothing: List[Int] = []
  puts(nothing.map { |x| x }.inspect)
  puts(nothing.filter { |_| true }.inspect)
  [1, 2].each { |x| puts(x) }
  3.times { |i| puts(i) }
  0.times { |_| puts(0) }
  (-2).times { |_| puts(9) }
  puts([[1, 2], [3]].map { |xs| xs.map { |x| x * 10 } }.inspect)
  puts([1, 2, 3].map(&twice).inspect)
  puts([1, 2, 3, 4].map { |x| x + [x].map { |y| y }.size }.filter { |x| x > 2 }.inspect)
end
