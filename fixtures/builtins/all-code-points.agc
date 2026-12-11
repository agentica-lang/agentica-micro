def main() -> Void
  i = 0
  while i < 1114112
    if i < 55296 || i > 57343
      c = String.from_code(i)
      puts("#{i} #{c.upcase.inspect} | #{c.downcase.inspect} | #{c.inspect} | #{("a" + c).inspect}")
    end
    i = i + 1
  end
end
