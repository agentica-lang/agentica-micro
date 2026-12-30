# The rules of the build of the Android app that need no Android tools: run by
# `just android-build-test`.

import Commands from "commands"
import Library from "library"
import Manifest from "manifest"
import Settings from "settings"

MANIFEST = "crates/adapters/android/app/AndroidManifest.xml"

def test_takes_an_app_id_of_two_or_more_parts() -> Result[Void]
  try passes(["", "a.b", "com.example.other", "A1_.b_2.c"], &Settings.app_id)
  refuses(
    ["one", "1a.b", "a.1b", "a.b.", ".a.b", "a..b", "a.b\n", "a.b\nc.d", "a.ñ", "a-b.c", " a.b"],
    &Settings.app_id,
  )
end

def test_takes_no_label_or_version_that_names_a_resource() -> Result[Void]
  for rule in [&Settings.label, &Settings.version]
    try passes(["", "Other & more", "a@b?", "<\"\\'$1\\0"], rule)
    try refuses(["@string/x", "?attr", " \t@x", "\n?x"], rule)
  end

  ok()
end

def test_takes_a_version_code_that_a_store_takes() -> Result[Void]
  try Test.eq(Settings.version_code(""), ok("1"))
  try passes(["1", "7", "2100000000"], &Settings.version_code)
  refuses(["0", "01", "-1", "1.0", " 1", "1\n", "2100000001", "99999999999"], &Settings.version_code)
end

def test_takes_only_the_words_of_the_other_settings() -> Result[Void]
  try Test.eq(["", "yes", "no"].map { |text| Settings.internet(text) }, [ok(true), ok(true), ok(false)])
  try Test.error?(Settings.internet("No"))
  words = ["", "any", "landscape", "portrait"].map { |text| Settings.orientation(text) }
  try Test.eq(words, [ok("unspecified"), ok("unspecified"), ok("sensorLandscape"), ok("sensorPortrait")])
  try refuses(["Any", "sideways"], &Settings.orientation)
  try passes(["", "game"], &Settings.category)
  refuses(["Game", "music"], &Settings.category)
end

def test_takes_a_key_with_its_alias_and_password_or_none() -> Result[Void]
  try Test.eq(Settings.key("", "", ""), ok(none))
  try Test.eq(Settings.key("k", "a", " p"), ok(some(Settings.Key(path: "k", alias: "a", pass: " p"))))
  for row in [["k", "", ""], ["k", "a", ""], ["k", "", "p"], ["", "a", ""], ["", "", "p"]]
    try Test.error?(Settings.key(row[0], row[1], row[2]))
  end

  ok()
end

def test_refuses_a_setting_with_the_exit_code_2() -> Result[Void]
  case Settings.app_id("one")
    ok(_) -> error("it takes the id")
    error(e) -> Test.eq(e.code, some(2))
  end
end

def test_gives_the_manifest_the_look_of_the_settings() -> Result[Void]
  text = try File.read_text(MANIFEST)
  try Test.eq(Manifest.with_look(text, Settings.Look()), ok(text))
  look = Settings.Look(label: "a&b<c\"d\\e'$1\\0", internet: false, orientation: "sensorPortrait", category: "game")
  changed = try Manifest.with_look(text, look)
  for part in [
    "android:label=\"a&amp;b&lt;c&quot;d\\\\e'$1\\\\0\"",
    "android:screenOrientation=\"sensorPortrait\"",
    "<application android:appCategory=\"game\"",
  ]
    try Test.assert(changed.include?(part), "no #{part}")
  end

  try Test.assert(!changed.include?("permission.INTERNET"), "it keeps the permission")
  Test.error?(Manifest.with_look("<manifest />", look))
end

def test_checks_the_alignment_of_each_load_segment() -> Result[Void]
  for align in ["0x4000", "0x8000", "0x10000", "0x200000", "0x0004000"]
    try Test.ok?(Library.check_alignment(headers(align)))
  end

  for align in ["0x1000", "0x2000", "0x0", "0x5000", "0xc000", "0x4001", "0x14000", "16384", "0x"]
    try Test.error?(Library.check_alignment(headers(align)))
  end

  Test.error?(Library.check_alignment(["  GNU_STACK 0x0 0x0 0x0 0x0 0x0 RW  0x4000"]))
end

def test_reads_the_build_id() -> Result[Void]
  try Test.eq(Library.build_id(["  GNU  0x14  NT_GNU_BUILD_ID", "    Build ID: 6b8d"]), "6b8d")
  Test.eq(Library.build_id(["no notes"]), "")
end

def test_keeps_the_exit_code_of_a_program() -> Result[Void]
  try Test.eq(code_of(Commands.run("sh", ["-c", "exit 3"])), 3)
  try Test.eq(code_of(Commands.run_quietly("sh", ["-c", "exit 4"], {"BUILD_TEST": "x"})), 4)
  try Test.eq(code_of(Commands.run("no-such-program", [])), 127)
  Test.eq(code_of(Commands.required("BUILD_TEST")), 1)
end

def test_gives_a_secret_as_it_is_to_one_program_only() -> Result[Void]
  secret = " a  b'c\"d$HOME\\n%s`x` \n"
  same = "test \"$BUILD_TEST\" = \"$1\""
  try Commands.run_quietly("sh", ["-c", same, "sh", secret], {"BUILD_TEST": secret})
  Commands.run("sh", ["-c", "test -z \"${BUILD_TEST+set}\""])
end

private

# 0 for one that worked.
def code_of[T](result: Result[T]) -> Int
  case result
    ok(_) -> 0
    error(e) -> e.code.unwrap_or(-1)
  end
end

def headers(align: String) -> List[String]
  row = "  LOAD           0x000000 0x0000000000000000 0x0000000000000000 0x01e6f8 0x01e6f8 R   "
  ["Program Headers:", row + "0x4000", row + align, "  GNU_RELRO      0x1 0x1 0x1 0x1 0x1 R   0x1"]
end

def passes(texts: List[String], rule: Fn[String, Result[String]]) -> Result[Void]
  for text in texts
    try Test.eq(rule.call(text), ok(text))
  end

  ok()
end

def refuses(texts: List[String], rule: Fn[String, Result[String]]) -> Result[Void]
  for text in texts
    try Test.assert(!rule.call(text).ok?, "it takes #{text.inspect}")
  end

  ok()
end
