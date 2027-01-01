# What the Android app keeps between runs, and what it reads that
# shipped bundled with it. First VM only, like Canvas. In a web page the
# browser keeps it: site/content/browser.md has what differs. On iOS all of
# this is the same.
#
# Three separate spaces: key-value pairs, private files of the app
# (gone when the app is uninstalled), and bundled assets (read-only,
# shipped next to the program). Names are paths in their own space;
# no directories, listing or sync in this shape.
#
# Limits (the same numbers in store.rs of micro-hosted and Store.java): a key or
# a name is 1 to 256 bytes of UTF-8; a value is at most 64 KiB; a
# private file and a bundled asset are at most 1 MiB. A file or asset
# name is a relative path: no leading "/", no "\" and no ".." or
# empty segment. Past a limit the call fails before anything is
# written (never a partial file) and, for the functions that return
# a Result, the program sees that failure as its Err string; a
# failure of `get` (no Result in its shape) fails the call itself.
# In the app a read needs room in the heap of the program for the limit, 64 KiB
# or 1 MiB, also for a short value: with less it fails.
# Writes are synced to storage; save on transitions, not per frame.

host module Store
  # The value of a key, or none when it has none.
  def get(key: String) -> Optional[String]

  # Keeps a value under a key, replacing the one it had.
  def set(key: String, value: String) -> Result[Void]

  # Drops a key. A key that has no value is not an error.
  def delete(key: String) -> Result[Void]

  # A private file as text. An error when the file is not there.
  def read_text(name: String) -> Result[String]

  # Writes a private file as text, replacing it and making it if needed.
  def write_text(name: String, text: String) -> Result[Void]

  # A private file as bytes. An error when the file is not there.
  def read_bytes(name: String) -> Result[Bytes]

  # Writes a private file as bytes, replacing it and making it if needed.
  def write_bytes(name: String, bytes: Bytes) -> Result[Void]

  # A bundled asset as bytes, read-only. An error when there is none.
  def asset(name: String) -> Result[Bytes]
end
