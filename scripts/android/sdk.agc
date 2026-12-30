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

def sdk() -> Result[Sdk]
  root = try Commands.required("sdk")
  ndk = "#{root}/ndk/#{try Commands.required("android_ndk")}"
  # `platform` has it in its path.
  _ = try Commands.required("android_platform")
  ok(
    Sdk(
      app: try Commands.required("app"),
      out: try Commands.required("out"),
      platform: try Commands.required("platform"),
      tools: "#{root}/build-tools/#{try Commands.required("android_build_tools")}",
      ndk: "#{ndk}/toolchains/llvm/prebuilt/linux-x86_64/bin",
      glslc: "#{ndk}/shader-tools/linux-x86_64/glslc",
    ),
  )
end

# A path of the caller, which starts at the folder of the call. "" stays so.
def from_call(folder: String, path: String) -> Result[String]
  return ok("") if path == ""

  ok((try Commands.lines("realpath", ["-m", "--", path], folder)).join("\n"))
end
