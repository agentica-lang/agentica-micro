def self_ref() -> TaskRef
  return Task.current
end

def check_ref() -> Void
  task = Task.spawn(&self_ref)
  ref = Task.await(task)
  if Task.id(task) != Task.id(ref) || Task.alive?(ref)
    System.exit(2)
  end
end

def main() -> Void
  n = 0
  while n < 1000000
    check_ref()
    n += 1
  end
end
