# The app of `just android`: app.agc FROM PROGRAM ARCH FEATURES, with the
# password of the key, or nothing, as its input (`</dev/null` by hand). The
# paths of the variables MICRO_APP_* start at the folder FROM. It needs the
# environment of the recipe: what `tools.sh` and the justfile export.

import Commands from "commands"
import Library from "library"
import Manifest from "manifest"
import Sdk from "sdk"
import Settings from "settings"
import Signing from "signing"

struct App
  id: String
  look: Settings.Look
  res: String
  code: String
  version: String
  key: Optional[Settings.Key]
end

def main() -> Void
  args = System.args()
  Commands.finish(build(args))
end

private

ABIS = {"aarch64": "arm64-v8a", "x86_64": "x86_64"}

def build(args: List[String]) -> Result[Void]
  return Commands.failed("usage: app.agc FROM PROGRAM ARCH FEATURES", 2) if args.size != 4

  pass = try Signing.read_pass()
  arch = args[2]
  return Commands.failed("Unsupported Android architecture: #{arch}") if !ABIS.key?(arch)

  sdk = try Sdk.sdk()
  try Signing.check_home()
  app = try read_app(args[0], pass)
  try compile_shaders(sdk)
  library = try compile_library(sdk, "#{arch}-linux-android", args[3])
  try start_folder(sdk, args[1])
  try add_library(sdk, library, "lib/#{ABIS[arch]}")
  try link_resources(sdk, app)
  try add_classes(sdk)
  sign(sdk, app.key)
end

def read_app(from: String, pass: String) -> Result[App]
  id = try Settings.app_id(Commands.env("MICRO_APP_ID"))
  label = try Settings.label(Commands.env("MICRO_APP_LABEL"))
  res = try read_res(from)
  code = try Settings.version_code(Commands.env("MICRO_APP_VERSION_CODE"))
  version = try read_version()
  look = Settings.Look(
    label: label,
    internet: try Settings.internet(Commands.env("MICRO_APP_INTERNET")),
    orientation: try Settings.orientation(Commands.env("MICRO_APP_ORIENTATION")),
    category: try Settings.category(Commands.env("MICRO_APP_CATEGORY")),
  )

  key = try Signing.owner_key(from, pass)
  try Signing.check_opens(key)
  ok(App(id: id, look: look, res: res, code: code, version: version, key: key))
end

def read_res(from: String) -> Result[String]
  res = try Sdk.from_call(from, Commands.env("MICRO_APP_RES"))
  return ok(res) if res == ""
  return Settings.refused("MICRO_APP_RES is not a folder: #{res}") if !kind?(res, "directory")
  # The manifest names this one. Only one with no qualifier takes the place of
  # the icon here on every screen.
  return ok(res) if kind?("#{res}/drawable/icon.xml", "file") or kind?("#{res}/drawable/icon.png", "file")

  Settings.refused("MICRO_APP_RES has no drawable/icon.xml or drawable/icon.png: #{res}")
end

# That of the VM, the end of its `cargo pkgid`, when there is none.
def read_version() -> Result[String]
  given = Commands.env("MICRO_APP_VERSION")
  return Settings.version(given) if given != ""

  id = (try Commands.lines("cargo", ["pkgid", "-p", "micro-android"])).join("")
  ok(id.replace("@", "#").split("#").last)
end

# The shaders are rebuilt with the pinned NDK glslc (the checked-in SPIR-V is
# what a plain cargo build of the android target includes).
def compile_shaders(sdk: Sdk.Sdk) -> Result[Void]
  shaders = "#{sdk.app}/../../vulkan/shaders"
  for name in ["canvas", "scene"]
    for stage in ["vert", "frag"]
      try Commands.run(
        sdk.glslc,
        ["-fshader-stage=#{stage}", "#{shaders}/#{name}.#{stage}", "-o", "#{shaders}/#{name}_#{stage}.spv"],
      )
    end
  end

  try Commands.run(sdk.glslc, ["#{shaders}/large.vert", "-o", "#{shaders}/large_vert.spv"])
  Commands.run(sdk.glslc, ["#{shaders}/plain.frag", "-o", "#{shaders}/plain_frag.spv"])
end

# Gives the path of the library.
def compile_library(sdk: Sdk.Sdk, target: String, features: String) -> Result[String]
  try Commands.run("rustup", ["target", "add", target])
  linker = "CARGO_TARGET_#{target.upcase.replace("-", "_")}_LINKER=#{sdk.ndk}/#{target}26-clang"
  flags = "RUSTFLAGS=#{Commands.env("RUSTFLAGS")} -C link-arg=-Wl,-z,max-page-size=16384,--build-id=sha1"
  build = ["build", "--locked", "--release", "--target", target, "-p", "micro-android", "--features", features]
  try Commands.run_with([linker, flags], "cargo", build)
  ok("target/#{target}/release/libmicro_android.so")
end

# An empty build folder with the program and the assets next to it.
def start_folder(sdk: Sdk.Sdk, program: String) -> Result[Void]
  build = "#{sdk.out}/build"
  try Path.remove(build)
  for folder in ["classes", "dex", "assets"]
    try Dir.mkdir("#{build}/#{folder}")
  end

  assets = "#{folder_of(program)}/assets"
  return Commands.failed("assets/main.agcb is reserved for the program") if File.lstat("#{assets}/main.agcb").ok?

  try Commands.run("cp", [program, "#{build}/assets/main.agcb"])
  return ok() if !kind?(assets, "directory")

  Commands.run("cp", ["-R", "#{assets}/.", "#{build}/assets/"])
end

def add_library(sdk: Sdk.Sdk, library: String, folder: String) -> Result[Void]
  try Dir.mkdir("#{sdk.out}/build/#{folder}")
  stripped = "#{sdk.out}/build/#{folder}/libmicro_android.so"
  try Commands.run("#{sdk.ndk}/llvm-strip", ["-o", stripped, library])
  Library.check_alignment(try Commands.lines("#{sdk.ndk}/llvm-readelf", ["-lW", stripped]))
end

def link_resources(sdk: Sdk.Sdk, app: App) -> Result[Void]
  build = "#{sdk.out}/build"
  aapt2 = "#{sdk.tools}/aapt2"
  try Commands.run(aapt2, ["compile", "--dir", "#{sdk.app}/res", "-o", "#{build}/res.zip"])
  overlay: List[String] = []
  if app.res != ""
    try Commands.run(aapt2, ["compile", "--dir", app.res, "-o", "#{build}/app-res.zip"])
    overlay = ["--auto-add-overlay", "-R", "#{build}/app-res.zip"]
  end

  manifest = "#{build}/AndroidManifest.xml"
  text = try File.read_text("#{sdk.app}/AndroidManifest.xml")
  try File.write_text(manifest, try Manifest.with_look(text, app.look))
  id: List[String] = []
  if app.id != ""
    id = ["--rename-manifest-package", app.id]
  end

  manifest_args = ["link", "-I", sdk.platform, "--manifest", manifest] + id
  version = ["--version-code", app.code, "--version-name", app.version]
  output = ["-A", "#{build}/assets", "-o", "#{build}/app.apk"]
  Commands.run(aapt2, manifest_args + version + output + overlay + ["#{build}/res.zip"])
end

def add_classes(sdk: Sdk.Sdk) -> Result[Void]
  build = "#{sdk.out}/build"
  classes = "#{build}/classes"
  sources = try Commands.lines("find", ["#{sdk.app}/java", "-name", "*.java"])
  javac = ["--release", "17", "-Xlint:-options", "-classpath", sdk.platform, "-d", classes]
  try Commands.run("javac", javac + sources)
  compiled = try Commands.lines("find", [classes, "-name", "*.class"])
  d8 = ["--release", "--min-api", "26", "--lib", sdk.platform, "--output", "#{build}/dex"]
  try Commands.run("#{sdk.tools}/d8", d8 + compiled)
  Commands.run("jar", ["--update", "--file", "app.apk", "-C", "dex", "classes.dex", "lib"], build)
end

def sign(sdk: Sdk.Sdk, owner: Optional[Settings.Key]) -> Result[Void]
  key = case owner
    some(k) -> k
    none -> try Signing.debug_key()
  end

  zipalign = "#{sdk.tools}/zipalign"
  aligned = "#{sdk.out}/build/aligned.apk"
  apk = "#{sdk.out}/agentica-micro.apk"
  try Commands.run(zipalign, ["-f", "-P", "16", "4", "#{sdk.out}/build/app.apk", aligned])
  try Signing.sign_apk(key, sdk.tools, aligned, apk)
  try Commands.run(zipalign, ["-c", "-P", "16", "4", apk])
  try Commands.run("#{sdk.tools}/apksigner", ["verify", "--verbose", apk])
  Commands.run("ls", ["-l", apk])
end

# As `dirname`.
def folder_of(path: String) -> String
  parts = path.split("/")
  return "." if parts.size == 1

  "#{parts.take(parts.size - 1).join("/")}/."
end

def kind?(path: String, kind: String) -> Bool
  case File.stat(path)
    ok(info) -> info.kind == kind
    error(_) -> false
  end
end
