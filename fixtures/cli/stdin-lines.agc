def main() -> Void
  while !IO.eof?()
    puts(IO.gets!().inspect)
  end
  puts(IO.read().inspect)
  puts(IO.gets!())
end
