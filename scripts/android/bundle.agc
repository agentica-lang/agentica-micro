# The bundle of `just android-bundle`, from what app.agc built: bundle.agc FROM,
# with the FROM, the input and the environment of app.agc.

import Commands from "commands"
import Library from "library"
import Sdk from "sdk"
import Signing from "signing"

def main() -> Void
  args = System.args()
  Commands.finish(build(args))
end

private

LIBRARY = "arm64-v8a/libmicro_android.so"
# Sounds are played from inside the APK, so they cannot be compressed there.
CONFIG = <<~JSON
  {"compression": {"uncompressedGlob": ["assets/**"]},
   "optimizations": {"uncompressNativeLibraries": {"enabled": true, "alignment": "PAGE_ALIGNMENT_16K"}}}
JSON

def build(args: List[String]) -> Result[Void]
  return Commands.failed("usage: bundle.agc FROM", 2) if args.size != 1

  pass = try Signing.read_pass()
  sdk = try Sdk.sdk()
  version = try Commands.required("bundletool")
  checksum = try Commands.required("bundletool_sha256")
  try Signing.check_home()
  bundle = "#{sdk.out}/agentica-micro.aab"
  tool = try bundletool(sdk, version, checksum)
  try Path.remove(bundle)
  base = try make_module(sdk)
  symbols = try make_symbols(sdk)
  unsigned = try make_bundle(sdk, tool, base, symbols)
  try sign(args[0], pass, unsigned, bundle)
  Commands.run("ls", ["-l", bundle])
end

# The path of the pinned bundletool, downloaded if it is not there.
def bundletool(sdk: Sdk.Sdk, version: String, checksum: String) -> Result[String]
  tool = "#{sdk.out}/bundletool-#{version}.jar"
  # A file that is not there, or that cannot be read, is downloaded.
  return ok(tool) if sha256(tool).unwrap_or("") == checksum

  site = "https://github.com/google/bundletool/releases/download"
  try Commands.run("curl", ["-fsSL", "-o", tool, "#{site}/#{version}/bundletool-all-#{version}.jar"])
  return error("#{tool} does not have the pinned checksum") if try sha256(tool) != checksum

  ok(tool)
end

def sha256(path: String) -> Result[String] = ok(OpenSSL.Digest.hexencode(try File.sha256(path)))

# The app in the layout of a module of a bundle.
def make_module(sdk: Sdk.Sdk) -> Result[String]
  build = "#{sdk.out}/build"
  folder = "#{build}/module"
  base = "#{build}/base.zip"
  convert = ["convert", "--output-format", "proto", "-o", "#{build}/proto.apk", "#{build}/app.apk"]
  try Commands.run("#{sdk.tools}/aapt2", convert)
  try Path.remove(folder)
  try Dir.mkdir("#{folder}/manifest")
  try Dir.mkdir("#{folder}/dex")
  try Commands.run("jar", ["--extract", "--file", "../proto.apk"], folder)
  try Path.rename("#{folder}/AndroidManifest.xml", "#{folder}/manifest/AndroidManifest.xml")
  try Path.rename("#{folder}/classes.dex", "#{folder}/dex/classes.dex")
  try Path.remove("#{folder}/META-INF")
  try Commands.run("jar", ["--create", "--no-manifest", "--file", base, "-C", folder, "."])
  ok(base)
end

# The names of the functions, for the crash reports of the store. A phone does
# not get them, and a store finds them by the build id.
def make_symbols(sdk: Sdk.Sdk) -> Result[String]
  symbols = "#{sdk.out}/build/libmicro_android.so.sym"
  library = "target/aarch64-linux-android/release/libmicro_android.so"
  try Commands.run("#{sdk.ndk}/llvm-objcopy", ["--strip-debug", library, symbols])
  id = try build_id(sdk, "#{sdk.out}/build/module/lib/#{LIBRARY}")
  if id == "" or id != try build_id(sdk, symbols)
    return error("libmicro_android.so and its symbols do not have the same build id")
  end

  ok(symbols)
end

def build_id(sdk: Sdk.Sdk, library: String) -> Result[String]
  ok(Library.build_id(try Commands.lines("#{sdk.ndk}/llvm-readelf", ["-n", library])))
end

def make_bundle(sdk: Sdk.Sdk, tool: String, base: String, symbols: String) -> Result[String]
  config = "#{sdk.out}/build/bundle.json"
  bundle = "#{sdk.out}/build/app.aab"
  try File.write_text(config, CONFIG)
  try Commands.run(
    "java",
    [
      "-jar",
      tool,
      "build-bundle",
      "--modules=#{base}",
      "--metadata-file=com.android.tools.build.debugsymbols/#{LIBRARY}.sym:#{symbols}",
      "--config=#{config}",
      "--output=#{bundle}",
    ],
  )

  try Commands.run_quietly("java", ["-jar", tool, "validate", "--bundle=#{bundle}"])
  ok(bundle)
end

def sign(from: String, pass: String, unsigned: String, bundle: String) -> Result[Void]
  case try Signing.owner_key(from, pass)
    some(key) -> Signing.sign_bundle(key, unsigned, bundle)
    none ->
      IO.warn("Signed with the debug key, which a store refuses: set MICRO_APP_KEY")
      Signing.sign_bundle(try Signing.debug_key(), unsigned, bundle)
  end
end
