def main() -> Void
  e: List[Int] = []
  ee: List[List[Int]] = [[], []]
  puts(e)
  puts(ee)
  puts([[1, 2], [], [3]])
  puts([[[1]], [[2, 3], []]])
  puts(["a\"b", "tab\t", "nl\n", "é λ", "", "\\", "\#{1}", "cr\r"])
  puts([1.5, -0.0, 2.0, 100000000.0, 1.0e22, 0.1])
  puts([true, false])
  puts([["x"], ["y", "z"]])
  puts("t:#{[1, 2]} #{["s"]}")
  IO.inspect([[1], [2]])
  a = [1, 2]
  b = [1, 2]
  c = [1, 2, 3]
  puts(a == b)
  puts(a == c)
  puts(a != c)
  puts(a == a)
  puts([[1], [2, 3]] == [[1], [2, 3]])
  puts([[1], [2, 3]] == [[1], [2, 4]])
  puts([[1], [2, 3]] == [[1], [2]])
  puts(["a", "b"] == ["a", "b"])
  puts(["a", "b"] == ["a", "c"])
  puts([1.5] == [1.5])
  puts([0.0] == [-0.0])
  puts(e == [])
  puts(ee == [[], []])
  puts(ee == [[]])
  puts([true] == [true])
  puts(a[0])
end
