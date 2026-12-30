# The manifest of the app, with the look that the settings give it.

import Settings from "settings"

def with_look(manifest: String, look: Settings.Look) -> Result[String]
  text = manifest
  if look.label != ""
    text = try edit(text, "android:label=\"Agentica Micro\"", "android:label=\"#{escaped(look.label)}\"")
  end

  if !look.internet
    text = try edit(text, "<uses-permission android:name=\"android.permission.INTERNET\" />", "")
  end

  text = try edit(
    text,
    "android:screenOrientation=\"unspecified\"",
    "android:screenOrientation=\"#{look.orientation}\"",
  )

  return ok(text) if look.category == ""

  edit(text, "<application", "<application android:appCategory=\"#{look.category}\"")
end

private

# Fails when the manifest no longer has what a setting changes.
def edit(text: String, from: String, to: String) -> Result[String]
  return error("no #{from} in the manifest") if !text.include?(from)

  ok(text.replace(from, to))
end

# For XML, and `\` for aapt2, which reads it as an escape.
def escaped(label: String) -> String
  label
    |> replace("\\", "\\\\")
    |> replace("&", "&amp;")
    |> replace("<", "&lt;")
    |> replace("\"", "&quot;")
end
