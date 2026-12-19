# Short sound effects for games, played from sounds bundled with the
# app (the assets `Store.asset` also reads). First VM only, like Canvas.
#
# A clip is loaded once and played many times, together with itself
# and with other clips: the phone mixes the plays. `play` gives the
# stream that play is, so it can be stopped early; a play that runs
# to the end of its clip needs no stop. When the app goes to the
# background every stream pauses, and they resume when it comes back.
#
# Limits (the same numbers in src/sound.rs and Sound.java): at most
# 16 clips loaded at a time, a bundled asset of at most 1 MiB and
# 10 seconds, and 8 streams sounding at once. At most the newest
# 8 plays are kept track of: a play past those stops the oldest
# play still tracked, even if it is a long sound whose shorter
# company has already ended on its own. A name is a relative
# path of 1 to 256 bytes: no leading "/", no "\" and no ".." or
# empty segment, as in Store. Past a limit, or with a name that has
# no asset, an asset that is not a sound, a volume outside 0.0 to
# 1.0 or a rate outside 0.5 to 2.0, the call fails with RUNTIME-HOST
# and nothing is loaded or played. Looped music is not here: a clip
# plays once, from its start.

host module Sound
  resource Clip

  # A bundled asset as a clip, ready to play. WAV, OGG and MP3 are
  # what the phone's sound pool takes. Loading waits until the clip
  # is decoded, so a `play` right after it sounds. A clip goes away
  # when the program drops it: its streams stop and its sound is
  # unloaded.
  def load(name: String) -> Clip

  # Plays a clip from its start, at `volume` (0.0 is silent, 1.0 is
  # full) and `rate` (1.0 is the recorded speed, 2.0 twice as fast
  # and an octave up). Gives the stream: stop that one play without
  # touching the others, even of the same clip.
  def play(clip: Clip, volume: Float, rate: Float) -> Int

  # Stops one play. `stream` must be a positive Int that fits in
  # 32 bits: any other value fails with RUNTIME-HOST. A positive
  # stream that already ended, or never was one, is harmless:
  # stopping it does nothing and is not an error.
  def stop(stream: Int) -> Void
end
