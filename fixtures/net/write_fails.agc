# A peer that closes early. The first error of the write buffer stays for each
# later call, and a read still works. The C VM prints this with one scheduler
# (`--schedulers 1`), as this VM has.
def main() -> Void
  listener = TCP.listen("127.0.0.1", 0).unwrap!
  near = TCP.connect("127.0.0.1", TCP.local_port(listener), 5000).unwrap!
  far = TCP.accept(listener, 5000).unwrap!
  TCP.send(far, "bye\n", 5000).unwrap!
  TCP.close(far)
  Task.sleep(20)
  _ = TCP.write(near, "a", 5000)
  Task.sleep(20)
  _ = TCP.write(near, "b", 5000)
  Task.sleep(20)
  IO.inspect(TCP.flush(near, 5000))
  IO.inspect(TCP.write(near, "c", 5000))
  IO.inspect(TCP.send(near, "d", 5000))
  IO.inspect(TCP.write_limit(near, 2048))
  IO.inspect(TCP.read_line(near, 5000))
end
