type Step = Fn[Int, Int]

type Same[T] = Fn[T, T]

type Again = Step

def apply(offset: Int = 0, step: Step) -> Int
  return step.call(3) + offset
end

def same[T](value: T, times: Int = 1, step: Same[T]) -> T
  result = value
  for _ in 0...times
    result = step.call(result)
  end
  return result
end

def again(offset: Int = 0, step: Again) -> Int
  return step.call(3) + offset
end

def double(n: Int) -> Int
  return n * 2
end

def double_text(text: String) -> String
  return text + text
end

def main() -> Void
  puts(apply do |n| n + 1 end)
  puts(apply { |n| n + 2 })
  puts(apply(10) do |n| n + 1 end)
  puts(apply(&double))
  puts(apply(10, &double))
  puts(same(4) do |n| n * 3 end)
  puts(same(4, 2) do |n| n * 3 end)
  puts(same("a", &double_text))
  puts(same("a", 3, &double_text))
  puts(again do |n| n - 1 end)
  puts(again { |n| n - 2 })
  puts(again(10, &double))
end
