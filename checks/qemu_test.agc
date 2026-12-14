# Runs each program under QEMU (`just qemu-run`) and compares its exit code,
# stdout and stderr with the files next to it: NAME.expected (stdout),
# NAME.stderr and NAME.exit (left out when empty and 0). Run from the root:
# `agentica test checks/qemu_test.agc --test-timeout-ms 600000`.

import Check from "outcome"

ROWS = 16
RUN_MS = 300000

struct Row
  program: String
  heap: Int = 524288
  input: String = "/dev/null"
end

def rows() -> List[Row]
  [
    Row(program: "fixtures/qemu/hello.agcb"),
    Row(program: "fixtures/qemu/hello-043.agcb"),
    Row(program: "fixtures/qemu/exit.agcb"),
    Row(program: "fixtures/qemu/heap-growth.agcb", heap: 65536),
    Row(program: "fixtures/board/echo.agcb", input: "fixtures/board/echo.input"),
    Row(program: "fixtures/board/timeout.agcb"),
    Row(program: "fixtures/board/gpio.agcb"),
    Row(program: "fixtures/board/pins.agcb"),
    Row(program: "fixtures/board/pinids.agcb"),
    Row(program: "fixtures/board/release.agcb"),
    Row(program: "fixtures/board/releasecap.agcb"),
    Row(program: "fixtures/board/releasetop.agcb"),
    Row(program: "fixtures/board/releasetail.agcb"),
    Row(program: "fixtures/board/hello.agcb"),
    Row(program: "fixtures/board/exit.agcb"),
    Row(program: "fixtures/board/radio.agcb"),
  ]
end

def run(row: Row) -> Result[Check.Outcome]
  args = ["qemu-run", row.program, row.heap.to_s, row.input]
  p = try Process.spawn_captured("just", args, Process.Options(pgroup: true))
  got = finish(p, row.program)
  Process.close(p)
  got
end

# The outcome of a captured run. A timeout or a failed wait is an error; the
# caller closes the process, and with it its process group, either way.
def finish(p: Process, program: String) -> Result[Check.Outcome]
  case Process.output(p, RUN_MS)
    ok(out) ->
      exit = try Process.wait(p, 10000)
      ok(Check.Outcome(exit: exit, stdout: out.stdout, stderr: out.stderr))
    error(e) -> error("#{program}: #{e.message}")
  end
end

def check(row: Row) -> Result[Void]
  want = try Check.expected(row.program)
  got = try run(row)
  Test.eq(got, want)
end

# Every program with a NAME.expected in the folders has a row, and the other
# way round, so a row cannot be left out by mistake.
def listed() -> Result[Void]
  found: List[String] = []
  for dir in ["fixtures/qemu", "fixtures/board"]
    for name in try Dir.list(dir, 1000)
      if name.end_with?(".expected")
        found = found.push("#{dir}/#{Check.without(name, ".expected")}.agcb")
      end
    end
  end
  programs = rows().map { |row| row.program }
  try Test.eq(programs.size, ROWS)
  Test.eq(found.sort, programs.sort)
end

def main() -> Void
  cases = rows().map { |row| Test.test(row.program) do check(row) end }
  Test.run(cases.push(Test.test("every program has a row") do listed() end))
end
