def reply() -> Int = 42

def main() -> Void
  i = 0
  while i < 1000000
    worker = Task.spawn(&reply)
    case Task.await(worker, 3600000)
      Await.Done(42) -> i += 1
      _ -> System.exit(1)
    end
  end
  puts(i)
end
