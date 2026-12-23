# Function calls: one that calls itself twice, and small ones in a loop.
def fib(n: Int) -> Int
  if n < 2
    return n
  end
  fib(n - 1) + fib(n - 2)
end

def add(a: Int, b: Int) -> Int
  a + b
end

def mix(total: Int, value: Int) -> Int
  add(total * 31, value) % 1000000007
end

def main() -> Void
  rounds = System.args.size + 1
  total = 0
  for round in 0...rounds
    total = mix(total, fib(16 + round % 2))
    i = 0
    while i < 3000
      total = mix(total, i)
      i += 1
    end
  end
  puts("calls #{rounds}: #{total}")
end
