def feed(ch: Channel[Int]) -> Void
  4.times do |i|
    ch.send(i + 10, 60000).unwrap!
  end
end

def main() -> Void
  ch: Channel[Int] = Channel.new(1)
  producer = Task.spawn(&feed, ch)
  [1, 2, 3, 4].each do |x|
    puts(x * 100 + ch.recv(60000).unwrap!)
  end
  Task.await(producer)
end
