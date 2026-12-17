# Connects to a host and port that never answer, given as arguments: one whose
# time ends, one that is cancelled, and one that the end of the run leaves.
def open(address: List[String]) -> Result[TCP.Socket]
  TCP.connect(address[0], address[1].to_i.unwrap!, 60000)
end

def main() -> Void
  address = System.args()
  IO.inspect(TCP.connect(address[0], address[1].to_i.unwrap!, 20))
  opening = Task.spawn(&open, address)
  Task.sleep(5)
  Task.cancel(opening)
  puts(Task.await(opening).ok?)
  Task.spawn(&open, address)
  Task.sleep(5)
end
