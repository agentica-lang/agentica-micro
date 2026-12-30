# The rules of the variables MICRO_APP_*, which site/content/android/index.md
# explains. An empty variable is as one that is not set.

import Regex from "std/regex"

import Commands from "commands"

# "" keeps what the manifest has.
struct Look
  label: String = ""
  internet: Bool = true
  orientation: String = "unspecified"
  category: String = ""
end

struct Key
  path: String
  alias: String
  pass: String
end

def app_id(text: String) -> Result[String]
  return ok(text) if text == "" or Regex.match?(text, /^[A-Za-z][A-Za-z0-9_]*(\.[A-Za-z][A-Za-z0-9_]*)+$/)

  refused(
    "MICRO_APP_ID is not an app id: #{text}\n" +
    "Use two or more parts joined by dots, each a letter and then letters, digits or _",
  )
end

def label(text: String) -> Result[String] = plain("MICRO_APP_LABEL", text)

def version(text: String) -> Result[String] = plain("MICRO_APP_VERSION", text)

def version_code(text: String) -> Result[String]
  return ok("1") if text == ""
  return ok(text) if Regex.match?(text, /^[1-9][0-9]{0,9}$/) and try text.to_i <= MAX_VERSION_CODE

  refused("MICRO_APP_VERSION_CODE is not a number from 1 to #{MAX_VERSION_CODE}: #{text}")
end

def internet(text: String) -> Result[Bool]
  case text
    "", "yes" -> ok(true)
    "no" -> ok(false)
    _ -> refused("MICRO_APP_INTERNET is not yes or no: #{text}")
  end
end

# The word of the manifest. `sensor` is either way up, as the phone is held.
def orientation(text: String) -> Result[String]
  case text
    "", "any" -> ok("unspecified")
    "landscape" -> ok("sensorLandscape")
    "portrait" -> ok("sensorPortrait")
    _ -> refused("MICRO_APP_ORIENTATION is not any, landscape or portrait: #{text}")
  end
end

def category(text: String) -> Result[String]
  return ok(text) if text == "" or text == "game"

  refused("MICRO_APP_CATEGORY is not game: #{text}")
end

# The key of the owner, or none for the debug key.
def key(path: String, alias: String, pass: String) -> Result[Optional[Key]]
  if path == ""
    return ok(none) if alias == "" and pass == ""

    return refused("MICRO_APP_KEY_ALIAS and MICRO_APP_KEY_PASS need MICRO_APP_KEY")
  end

  return refused("MICRO_APP_KEY needs MICRO_APP_KEY_ALIAS and MICRO_APP_KEY_PASS") if alias == "" or pass == ""

  ok(some(Key(path: path, alias: alias, pass: pass)))
end

def refused[T](message: String) -> Result[T] = Commands.failed(message, 2)

private

MAX_VERSION_CODE = 2_100_000_000

# aapt2 reads a value that starts so as the name of a resource.
def plain(name: String, text: String) -> Result[String]
  start = text.strip
  return refused("#{name} cannot start with @ or ?: #{text}") if start.start_with?("@") or start.start_with?("?")

  ok(text)
end
