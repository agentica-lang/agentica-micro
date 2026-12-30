# The key of the app. Only the programs here get its password, each in its own
# environment: `just` takes it out of the one of the build (tools.sh) and gives
# it by standard input.

import Commands from "commands"
import Sdk from "sdk"
import Settings from "settings"

PASS = "MICRO_APP_KEY_PASS"

# Reads the input to its end, before any other program starts.
def read_pass() -> Result[String]
  bytes = try IO.read_bytes(MAX_PASS_BYTES)
  case String.from_bytes(bytes)
    ok(pass) -> ok(pass)
    error(_) -> Settings.refused("#{PASS} is not UTF-8")
  end
end

# The key of MICRO_APP_KEY, or none for the debug key.
def owner_key(from: String, pass: String) -> Result[Optional[Settings.Key]]
  path = try Sdk.from_call(from, Commands.env("MICRO_APP_KEY"))
  Settings.key(path, Commands.env("MICRO_APP_KEY_ALIAS"), pass)
end

def check_opens(owner: Optional[Settings.Key]) -> Result[Void]
  case owner
    none -> ok()
    some(key) ->
      args = ["-list", "-keystore", key.path, "-alias", key.alias, "-storepass:env", PASS]
      case with_pass(key, "keytool", args)
        ok(_) -> ok()
        error(e) ->
          IO.warn(e.message)
          Settings.refused("MICRO_APP_KEY does not open, or has no such alias: #{key.path}")
      end
  end
end

# Fails before the build starts when the debug key will have no HOME.
def check_home() -> Result[Void]
  return ok() if Commands.env("MICRO_APP_KEY") != ""

  _ = try Commands.required("HOME")
  ok()
end

# The debug key of the Android tools, made if there is none. Its password is
# the one that everybody knows.
def debug_key() -> Result[Settings.Key]
  folder = "#{try Commands.required("HOME")}/.android"
  key = Settings.Key(path: "#{folder}/debug.keystore", alias: "androiddebugkey", pass: "android")
  return ok(key) if File.stat(key.path).ok?

  try Dir.mkdir(folder)
  try Commands.run(
    "keytool",
    [
      "-genkeypair",
      "-keystore",
      key.path,
      "-storepass",
      key.pass,
      "-alias",
      key.alias,
      "-keyalg",
      "RSA",
      "-validity",
      "10000",
      "-dname",
      "CN=Android Debug,O=Android,C=US",
    ],
  )

  ok(key)
end

def sign_apk(key: Settings.Key, tools: String, from: String, to: String) -> Result[Void]
  pass = "env:#{PASS}"
  args = ["sign", "--ks", key.path, "--ks-key-alias", key.alias, "--ks-pass", pass, "--key-pass", pass]
  with_pass(key, "#{tools}/apksigner", args + ["--out", to, from])
end

def sign_bundle(key: Settings.Key, from: String, to: String) -> Result[Void]
  with_pass(key, "jarsigner", ["-keystore", key.path, "-storepass:env", PASS, "-signedjar", to, from, key.alias])
end

private

MAX_PASS_BYTES = 1_048_576

def with_pass(key: Settings.Key, command: String, args: List[String]) -> Result[Void]
  Commands.run_quietly(command, args, {PASS: key.pass})
end
