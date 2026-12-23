# A map with Int keys: get, put, delete and a walk.
def main() -> Void
  rounds = System.args.size + 1
  total = 0
  for round in 0...rounds
    counts: Map[Int, Int] = {}
    i = 0
    while i < 3000
      key = (i * 7919 + round) % 509
      counts = counts.put(key, counts.get(key, 0) + 1)
      i += 1
    end
    j = 0
    while j < 509
      if j % 3 == 0 && counts.has_key?(j)
        counts = counts.delete(j)
      end
      j += 1
    end
    for key in counts.keys
      total = (total + key * counts[key]) % 1000000007
    end
  end
  puts("maps #{rounds}: #{total}")
end
