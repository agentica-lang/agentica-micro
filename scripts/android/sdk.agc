# The folders and tools of the build. tools.sh exports the first ones, as it
# has them for the recipes too, and the justfile the versions.

import Commands from "commands"

struct Sdk
  app: String
  out: String
  platform: String
  tools: String
  ndk: String
  glslc: String
end

def sdk() -> Sdk
  root = Commands.env("sdk")
  ndk = "#{root}/ndk/#{Commands.env("android_ndk")}"
  Sdk(
    app: Commands.env("app"),
    out: Commands.env("out"),
    platform: Commands.env("platform"),
    tools: "#{root}/build-tools/#{Commands.env("android_build_tools")}",
    ndk: "#{ndk}/toolchains/llvm/prebuilt/linux-x86_64/bin",
    glslc: "#{ndk}/shader-tools/linux-x86_64/glslc",
  )
end

# A path of the caller, which starts at the folder of the call. "" stays so.
def from_call(folder: String, path: String) -> Result[String]
  return ok("") if path == ""

  ok((try Commands.lines("realpath", ["-m", "--", path], folder)).join("\n"))
end
