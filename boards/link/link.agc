# Other VMs of this program, one for each core that the target has (micro's
# `link` adapter). Each runs the whole program again with its own heap and its
# own tasks. They share nothing: a message is a copy.
#
# Copy this module into the program, and declare there the `Message` type that
# its VMs speak: a struct or an enum of numbers, Bool, String, Bytes, List, Map,
# Optional, Result and other structs and enums.
#
# `send` and `recv` must name the same type, here and on both sides. Nothing
# checks it: with two types a message can be read as the wrong one with no
# error, such as one field in the place of another. For more than one shape
# use an enum.
#
# A VM that only sends, with no limit of time, can wait for ever: the other one
# may do the same with both ways full. Keep a task that receives, or a limit.
#
# The time of a call that waits goes on while the app is hidden, as that of
# `Time.monotonic_ms` does.
#
# An error has one of these kinds: link.timeout (nothing in that time),
# link.closed (a side called `close`, or the VM that started the other dropped
# its Peer), link.ended (the other program is over), link.crashed (with its
# diagnostic), link.too_big (a message larger than the room) or link.no_heap
# (the next message does not fit in this heap; it stays the next).

host module Link
  # The VM at the other end. Dropping the last copy of one that `start` gave
  # closes both ways.
  resource Peer


  # How many VMs can run at the same time.
  def cores() -> Int

  # Starts this program in another VM, with `args` for its `System.args`.
  # `room` is the bytes that can wait each way, 16 MiB at most.
  # A target with one VM gives an error.
  def start(args: List[String], room: Int) -> Result[Peer]

  # The VM that started this one, `none` in the first one.
  def parent() -> Optional[Peer]

  # Copies the message out. It waits while the room is full; 0 does not wait.
  def send(peer: Peer, message: Message, timeout_ms: Int) -> Result[Void]

  # After giving every message sent, recv gives the latest reason on the pipe:
  # link.closed after close or a dropped peer, and link.ended or link.crashed
  # when the other VM exits, even if it called close first.
  # Handle link.closed and link.ended alike: link.closed can come before a
  # crash is known, or stay the final reason if the other VM dropped the peer.
  def recv(peer: Peer, timeout_ms: Int) -> Result[Message]

  # Sends no more. What the other side sends still comes.
  def close(peer: Peer) -> Void
end
