# The entropy host module of the micro profile: the declaration a target ships as `boards/net/random.agc`, which
# this package carries so that the import resolves the same way in both trees. The target registers an
# implementation under the name `NetRandom`; nothing here generates a byte.

host module NetRandom
  # `count` unpredictable bytes from the target's entropy source (the hosted `/dev/urandom`, Android
  # `SecureRandom` or its `/dev/urandom`). At most 64 bytes are asked of it: a call for more is refused by the
  # host (`RUNTIME-HOST`). A host returns exactly `count` bytes or refuses the call; the client checks the
  # size anyway and writes nothing on a wrong size. The websocket client asks for 16 bytes (the
  # `Sec-WebSocket-Key`) and 4 (each frame mask), and every byte must be unpredictable: no clock seed, as
  # RFC 6455 requires of masking keys.
  def bytes(count: Int) -> Bytes
end
