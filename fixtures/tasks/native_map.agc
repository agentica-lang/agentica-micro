def double(n: Int) -> Int
  return n * 2
end

def main() -> Void
  {"a": 1, "b": 2}.each do |k, v|
    t = Task.spawn(&double, v)
    puts("#{k}:#{Task.await(t)}")
  end
end
