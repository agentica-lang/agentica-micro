def add(acc: Int, x: Int) -> Int = acc + x

def main() -> Void
  xs = [5, 3, 8, 1, 9, 2]
  puts(xs.reduce(0) do |a, x| a * 3 - x end)
  puts(xs.reduce(100, &add))
  nothing: List[Int] = []
  puts(nothing.reduce(7) do |a, x| a + x end)
  puts(xs.any? { |x| x > 8 })
  puts(xs.any? do |x|
    puts(x)
    x > 3
  end)
  puts(xs.all? do |x|
    puts(x)
    x < 5
  end)
  puts(xs.all? { |x| x > 0 })
  puts(nothing.any? { |_| true })
  puts(nothing.all? { |_| false })
  puts(xs.sort_by { |x| x })
  puts(xs.sort_by { |x| 0 - x })
  puts(xs.sort_by { |x| x % 3 })
  puts(["pear", "fig", "apple", "kiwi", "date"].sort_by { |s| s.size })
  puts(["pear", "fig", "apple", "kiwi", "date"].sort_by { |s| s })
  puts([2.5, 0.0, 1.5, 0.5].sort_by { |x| 0.0 - x })
  puts(["b", "a"].sort_by { |s| s })
  puts(nothing.sort_by { |x| x })
  puts([4].sort_by { |x| x })
  (1..4).each { |i| puts(i) }
  (1...4).each { |i| puts(i) }
  (4..1).each { |i| puts(i) }
  1.upto(3) do |i| puts(i) end
  3.upto(1) do |i| puts(i) end
  3.downto(1) do |i| puts(i) end
  1.downto(3) do |i| puts(i) end
  2.upto(2) do |i| puts(i) end
  2.downto(2) do |i| puts(i) end
  puts(xs.map { |x| xs.reduce(x) do |a, y| a + y end }.sort_by { |v| 0 - v })
end
