# What the Android app keeps between runs, and what it reads that
# shipped bundled with it. Draft contract (frozen shape, no code yet):
# the storage lane registers this module with a Rust and a Java side.
# Programs must not import it until that lane lands.
#
# Three separate spaces: key-value pairs, private files of the app
# (gone when the app is uninstalled), and bundled assets (read-only,
# shipped next to the program). Names are paths in their own space;
# no directories, listing or sync in this shape.
#
# Size limits are part of the storage lane to set, not of this shape.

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
