def bad() -> Result[Int]
  return ok(1 / 0)
end

def main() -> Void
  final_exit = System.args().size() > 0
  if final_exit
    puts("before")
  end
  _ = Task.await(Task.spawn(&bad))
  Task.sleep(50)
  if final_exit
    System.exit(7)
  end
  IO.warn("more")
  puts("survived")
  System.exit(7)
end
