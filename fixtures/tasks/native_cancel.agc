def blocked(ch: Channel[Int]) -> Result[Int]
  values = [1, 2].map do |x|
    if x == 2
      _ = ch.recv(60000)
    end
    x
  end
  puts(values.inspect)
  return ok(1)
end

def main() -> Void
  ch: Channel[Int] = Channel.new()
  tasks = (1..128).to_a.map { |_| Task.spawn(&blocked, ch) }
  Task.sleep(0)
  puts(Task.pending_count())
  tasks.each { |t| Task.cancel(t) }
  puts(Task.await(tasks[0]).message())
  puts(Task.pending_count())
end
