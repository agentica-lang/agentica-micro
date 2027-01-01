# Short sound effects and music for games, played from sounds bundled
# with the app (the assets `Store.asset` also reads). First VM only,
# like Canvas.
#
# A clip is loaded once and played many times, together with itself
# and with other clips: the phone mixes the plays. `play` gives the
# stream that play is, so it can be stopped early; a play that runs
# to the end of its clip needs no stop. When the app goes to the
# background every stream pauses, and they resume when it comes back.
#
# Limits of clips (the same numbers in sound.rs of micro-hosted and
# Sound.java): at most 16 clips loaded at a time, a bundled asset of at
# most 1 MiB and 10 seconds, and 8 streams sounding at once. At most the newest
# 8 plays are kept track of: a play past those stops the oldest
# play still tracked, even if it is a long sound whose shorter
# company has already ended on its own. A name is a relative
# path of 1 to 256 bytes: no leading "/", no "\" and no ".." or
# empty segment, as in Store. Past a limit, or with a name that has
# no asset, a clip that is not a sound, a volume outside 0.0 to
# 1.0 or a rate outside 0.5 to 2.0, the call fails with RUNTIME-HOST
# and nothing is loaded or played.
#
# Music is one bundled track, read from its file as it plays, that the
# program starts and forgets. It is apart from the clips: it takes none
# of the 16 clips or 8 streams, and no effect cuts it. A track is at
# most 8 MiB (the number is in Music.java; 3 minutes at 320 kbit/s are
# about 7), of any length. It goes silent with the app in the
# background, comes back with it, and stops when the program ends or
# fails. It does not ask other apps to be quiet: it plays over theirs.

host module Sound
  resource Clip

  # A bundled asset as a clip, ready to play. WAV, OGG and MP3 are
  # what the phone's sound pool takes. Loading waits until the clip
  # is decoded, so a `play` right after it sounds. On iOS only the
  # newest play is heard of those asked while the audio starts, at the
  # first sound and after the background. A clip goes away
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

  # Starts a bundled track (WAV, OGG or MP3) as the music, in place of
  # the one there was, at `volume` (0.0 to 1.0). With `repeat` it starts over at its end
  # until something stops it; without, it plays once. It returns at
  # once and the track sounds a moment later. A name with no asset, a
  # file past 8 MiB or a bad volume fails with RUNTIME-HOST, and the
  # music there was goes on. A file that is not a sound is only found
  # as it starts: there is no music, and the log says so.
  #
  # OGG (Vorbis) repeats best. An MP3 starts and ends with silence that
  # the phone can cut only when its encoder wrote how long it is (the
  # LAME tag).
  def play_music(name: String, volume: Float, repeat: Bool) -> Void

  # The volume of the music that plays now. The next `play_music` brings
  # its own.
  def music_volume(volume: Float) -> Void

  # Holds the music where it is, until `resume_music` or `play_music`.
  def pause_music() -> Void

  def resume_music() -> Void

  # Ends the music; `resume_music` does not bring it back. With no music
  # these four calls do nothing and are not an error.
  def stop_music() -> Void
end
