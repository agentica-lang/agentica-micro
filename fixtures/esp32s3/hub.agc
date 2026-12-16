def clean(text: String) -> String
  out = ""
  for c in text.chars
    if c == String.from_code(8)
      if out.length > 0
        out = out.slice(0, out.length - 1)
      end
    else
      out = out + c
    end
  end
  return out
end

def main() -> Void
  puts("== AGENTICA MICRO HUB ==")
  puts("1 = badge info")
  puts("2 = echo test")
  puts("q = quit")
  while true
    puts("> ")
    line = clean(IO.gets!())
    if line == "q"
      puts("bye")
      return
    else
      if line == "1"
        puts("Goatmire Badge")
        puts("Chip: ESP32-S3 240MHz")
        puts("Flash: 4 MB")
      else
        if line == "2"
          puts("type something:")
          puts("echo: #{clean(IO.gets!())}")
        else
          puts("echo: #{line}")
        end
      end
    end
  end
end
