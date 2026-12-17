# Ends with bytes in the write buffer, for a peer at the port of its argument.
def main() -> Void
  port = System.args()[0].to_i.unwrap!
  socket = TCP.connect("127.0.0.1", port, 60000).unwrap!
  TCP.write_limit(socket, 16777216).unwrap!
  TCP.write(socket, "x" * 16777216, 60000).unwrap!
end
