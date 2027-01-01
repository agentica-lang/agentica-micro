# Cheap things the phone already does, with no permission to ask for: open
# a page or another app, share text, the clipboard, the language, a short
# vibration and the motion sensors. First VM only, like Canvas. The UI kit
# (`boards/android/ui.agc`) wraps these as commands and a subscription;
# this module is for programs that draw with Canvas. In a web page a part of it
# works: site/content/browser.md says which.
#
# On iOS `vibrate` is one tap of no length, and `sensors` gives no readings. For
# a text that another app copied, `clipboard_get` waits while iOS asks the user,
# and gives `none` if the answer is no. That is the answer for this text until
# the app was in the background. The simulator of Xcode 27 gives `none` with no
# question. With a share sheet open, `share_text` does nothing. Before iOS 17 a
# url does not open if its host has other letters than those of a url, as "ñ".
#
# A text is 1 to 65,536 bytes. Polling the clipboard gives `none` when the
# phone gives no text — nothing there, a clip that is not text (only the
# clip's own text is read; a uri is never loaded to coerce it), or an app
# in the background — and a longer text is cut at the limit, at a whole
# character; a clipboard holding an empty text (put there by another app:
# `clipboard_set` itself refuses an empty text) reads as `some("")`. A
# vibration is 0 to 10,000 ms. Past a limit the call fails with
# RUNTIME-HOST. The sensors pause
# with the app: no reading is queued while it is paused, the ones queued
# at the pause are dropped, and they come again on resume only if still
# asked for.
#
# Where the phone cannot do a thing (no app for a url, say), the call
# quietly does nothing: asking is never an error beyond the limits above.
# The sensors give their readings as `Event.Sensor`, the newest unread
# one of each kind.

host module Phone
  # Opens `url` as the phone opens a link: the browser for a web page, the
  # app for any other scheme it handles.
  def open_url(url: String) -> Void

  # Lets the user share `text` with another app, through the phone's own
  # chooser.
  def share_text(text: String) -> Void

  # Puts `text` on the clipboard, where the user can paste it (the
  # keyboard's paste is read with `Event.Text`).
  def clipboard_set(text: String) -> Void

  # What is on the clipboard now, as it is — with any NUL or control
  # characters in it, unchanged (unlike typed input, nothing is
  # normalized): `some("")` for a clipboard holding an empty text, or
  # none when the phone gives no text.
  def clipboard_get() -> Optional[String]

  # The language that the user wants, as a BCP 47 tag: "pt-BR", "tr-TR",
  # "zh-Hans-CN", or "tr" with no region. It is the first language of the
  # phone, or the one set for this app alone (Android 13 and newer). It is
  # never empty: "und" means that the phone gives none.
  # Compare the parts between the "-", not the whole tag: more may follow,
  # such as the digits in "ar-EG-u-nu-latn". The user may change it while
  # the program runs, and no event says so: call it again to know.
  def language() -> String

  # Vibrates for `ms` milliseconds; 0 does nothing.
  def vibrate(ms: Int) -> Void

  # Asks for the readings of the accelerometer and the gyroscope as
  # `Event.Sensor`, or stops them. Asking again for what is already on
  # does nothing, and asking again after one was refused retries. While
  # the app is paused no reading comes; on resume they come again only
  # if this is on.
  def sensors(on: Bool) -> Void
end
