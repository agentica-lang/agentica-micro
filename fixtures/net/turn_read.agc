# A line comes for the first reader at the moment the time of the second one
# ends: the second one never read, so the socket stays open. Only `FakeNet`
# gives this order, so the output is the rule of upstream's `agc_handle_wait`,
# written by hand.
def long(socket: TCP.Socket) -> Result[String]
  TCP.read_line(socket, 5000)
end

def short(socket: TCP.Socket) -> Result[String]
  TCP.read_line(socket, 20)
end

def main() -> Void
  listener = TCP.listen("127.0.0.1", 0).unwrap!
  near = TCP.connect("127.0.0.1", TCP.local_port(listener), 5000).unwrap!
  far = TCP.accept(listener, 5000).unwrap!
  first = Task.spawn(&long, near)
  second = Task.spawn(&short, near)
  Task.sleep(5)
  TCP.send(far, "line\n", 5000).unwrap!
  IO.inspect(Task.await(first))
  IO.inspect(Task.await(second))
  TCP.send(far, "next\n", 5000).unwrap!
  IO.inspect(TCP.read_line(near, 5000))

  # The times of a reader and of the one behind it end at once.
  first = Task.spawn(&short, near)
  second = Task.spawn(&short, near)
  IO.inspect(Task.await(first))
  IO.inspect(Task.await(second))
end
