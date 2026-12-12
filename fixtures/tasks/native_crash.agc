def boom() -> Result[Int]
  return ok(42 / 0)
end

def main() -> Void
  t = Task.spawn(&boom)
  "ab".each_char do |c|
    Task.sleep(5)
    puts(c)
  end
  puts(Task.await(t).message())
end
