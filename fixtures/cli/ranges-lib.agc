def main() -> Void
  r = 3..6
  open = 3...6
  puts(r)
  puts(open)
  puts([r, open])
  puts("#{r} #{open}")
  puts(r == (3..6))
  puts(r != open)
  puts(r == open)
  puts(r.size + open.size)
  puts(r.to_a)
  puts(open.to_a)
  puts((5..2).to_a)
  puts((5...5).size)
  puts([r.include?(6), open.include?(6), r.include?(2)])
  total = 0
  for i in r
    total += i
  end
  for i in open
    total += i * 10
  end
  backwards = 9..1
  for _ in backwards
    total += 1000
  end
  puts(total)
  limit = 9223372036854775807
  top = (limit - 1)..limit
  for i in top
    puts(i)
  end
  puts(top.size)
  puts((0..limit).include?(limit))
  puts((1..1048576).to_a.size)
end
