# Many tasks wait for input at once, so what an idle connection holds shows in
# a small heap. Each one has read a large line before.
def line(socket: TCP.Socket) -> Result[String]
  TCP.read_line(socket, 60000)
end

def bytes(socket: TCP.Socket) -> Result[String]
  String.from_bytes(try TCP.recv_bytes(socket, 1048576, 60000))
end

def main() -> Void
  listener = TCP.listen("127.0.0.1", 0).unwrap!
  port = TCP.local_port(listener)
  large = "x" * 60000 + "\n"
  nears: List[TCP.Socket] = []
  tasks: List[Task[Result[String]]] = []
  for n in 1..40
    near = TCP.connect("127.0.0.1", port, 60000).unwrap!
    far = TCP.accept(listener, 60000).unwrap!
    TCP.send(near, large, 60000).unwrap!
    TCP.read_line(far, 60000).unwrap!
    nears = nears.push(near)
    if n % 2 == 0
      tasks = tasks.push(Task.spawn(&line, far))
    else
      tasks = tasks.push(Task.spawn(&bytes, far))
    end
  end
  Task.sleep(50)
  total = 0
  for n in 0..39
    TCP.send(nears[n], "hello\n", 60000).unwrap!
    total += Task.await(tasks[n]).unwrap!.length
  end
  puts(total)
end
