def main() -> Void
  ch: Channel[Int] = Channel.new(1)
  i = 0
  while i < 1000000
    case ch.recv(1)
      ok(_) -> System.exit(1)
      error(_) -> i = i + 1
    end
  end
  puts(i)
end
