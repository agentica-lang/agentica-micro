# What a run gives, and what the files next to a program say it must give.

struct Outcome
  exit: Int
  stdout: String
  stderr: String
end

def without(text: String, suffix: String) -> String = text.slice(0, text.length - suffix.length)

# NAME.expected (stdout), NAME.stderr and NAME.exit, the last two left out
# when empty and 0.
def expected(program: String) -> Result[Outcome]
  stem = without(program, ".agcb")
  stdout = try File.read_text(stem + ".expected", 1000)
  stderr = try beside(stem + ".stderr", "")
  exit = try beside(stem + ".exit", "0")
  ok(Outcome(exit: try exit.strip.to_i, stdout: stdout, stderr: stderr))
end

# A golden of fixtures/conformance: JSON with the exit code and the lines.
def golden(program: String) -> Result[Outcome]
  text = try File.read_text(without(program, ".agcb") + ".expected", 1000)
  want = try JSON.decode(text, Golden, false)
  ok(Outcome(exit: want.exit, stdout: want.stdout.join("\n"), stderr: want.stderr.join("\n")))
end

private

struct Golden
  exit: Int
  stdout: List[String]
  stderr: List[String]
end

# The text of the file, or `missing` when there is no such file. Any other
# failure (a file that cannot be read) is an error.
def beside(path: String, missing: String) -> Result[String]
  case File.read_text(path, 1000)
    ok(text) -> ok(text)
    error(e) if e.kind == "io.not_found" -> ok(missing)
    error(e) -> error(e)
  end
end
