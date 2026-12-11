# s.each_char visits the characters in order, the unit of length and at; s.chars lists them, so for takes it.
def main() -> Void
  "".each_char do |c| puts("never #{c}") end
  "héllo 😀".each_char do |c| puts("#{c} #{c.bytesize}") end
  parts = "añ😀".chars
  puts(parts.inspect)
  for c in parts
    puts(c.upcase)
  end
  puts("".chars.size)
  puts(String.chars("ab").join("-"))
end
