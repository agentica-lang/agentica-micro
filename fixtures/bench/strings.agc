# Text: interpolation, join, split and a walk by character.
def line(round: Int, words: List[String]) -> String
  parts = words.map do |word| "#{word}=#{(round * 31 + word.size) % 97}" end
  "#{round}: " + parts.join(" ")
end

def digits(text: String) -> Int
  total = 0
  i = 0
  while i < text.size
    code = text.at(i).code
    if code >= 48 && code <= 57
      total += code - 48
    end
    i += 1
  end
  total
end

def main() -> Void
  words = ["alpha", "beta", "gamma", "delta"]
  rounds = 60 * (System.args.size + 1)
  total = 0
  for round in 0...rounds
    text = line(round, words)
    total += digits(text) + text.split(" ").size
  end
  puts("strings #{rounds}: #{total}")
end
