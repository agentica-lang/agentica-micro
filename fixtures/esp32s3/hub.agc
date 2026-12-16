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
  out
end

def spin_demo() -> Void
  puts(String.from_code(12))
  # The board spends the key that ends the demo on a bare newline,
  # so the first line read here (empty) is the way out.
  IO.gets!()
end

def menu() -> Void
  puts("== AGENTICA MICRO HUB ==")
  puts("1 = badge info")
  puts("2 = echo test")
  puts("3 = spin demo")
  puts("q = quit")
end

def main() -> Void
  menu()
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
          if line == "3"
            spin_demo()
            menu()
          else
            # An empty line is how the board hands back from the
            # spin demo (or a bare Enter): show the menu again.
            if line.length == 0
              menu()
            else
              puts("echo: #{line}")
            end
          end
        end
      end
    end
  end
end
