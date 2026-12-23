import Queue from "std/queue"

def main() -> Void
  q = Queue.push(Queue.from(["a"]), "b")
  puts(Queue.size(q))
  puts(Queue.peek(q))
  popped = Result.unwrap!(Queue.pop(q))
  puts("#{popped.value} #{popped.remaining}")
  empty: Queue.Queue[String] = Queue.new()
  IO.inspect(Queue.pop(empty))
  puts(Queue.empty?(popped.remaining))
end
