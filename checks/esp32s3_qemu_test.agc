# Runs programs under Espressif's QEMU (`just esp32s3-qemu-run`) and compares
# the exit code and the stdout and stderr it saved with the goldens of
# fixtures/conformance (the C VM of the pin) or, for heap-growth and the
# named GIFs, the files next to it. Run from the root, with ESP_QEMU set:
# `agentica test checks/esp32s3_qemu_test.agc --test-timeout-ms 600000`.

import Check from "outcome"

GOLDENS = [
  "arithmetic",
  "strings",
  "lists",
  "maps",
  "closures",
  "results",
  "task-basic",
  "channel-fifo",
  "json-round-trip",
]
HEAP_GROWTH = "fixtures/qemu/heap-growth.agcb"
GIFS = "fixtures/esp32s3/gifs.agcb"
SAVED = "crates/adapters/esp32s3/target/qemu"
RUN_MS = 300000

def run(program: String, heap: Int) -> Result[Check.Outcome]
  args = ["esp32s3-qemu-run", program, heap.to_s]
  p = try Process.spawn_captured("just", args, Process.Options(pgroup: true))
  exit = finish(p, program)
  Process.close(p)
  ok(
    Check.Outcome(
      exit: try exit,
      stdout: try File.read_text("#{SAVED}/out.txt", 1000),
      stderr: try File.read_text("#{SAVED}/err.txt", 1000),
    ),
  )
end

# The exit code of a run. A timeout or a failed wait is an error; the caller
# closes the process, and with it its process group, either way.
def finish(p: Process, program: String) -> Result[Int]
  case Process.output(p, RUN_MS)
    ok(_) -> Process.wait(p, 10000)
    error(e) -> error("#{program}: #{e.message}")
  end
end

def golden_row(name: String) -> Result[Void]
  program = "fixtures/conformance/#{name}.agcb"
  want = try Check.golden(program)
  got = try run(program, 262144)
  Test.eq(got, want)
end

def expected_row(program: String, heap: Int) -> Result[Void]
  want = try Check.expected(program)
  got = try run(program, heap)
  Test.eq(got, want)
end

def main() -> Void
  cases = GOLDENS.map { |name| Test.test(name) do golden_row(name) end }
  heap = Test.test("heap-growth with 65536 bytes") do expected_row(HEAP_GROWTH, 65536) end
  gifs = Test.test("Screen.load_gif by name") do expected_row(GIFS, 262144) end
  count = Test.test("the run has eleven rows") do Test.eq(GOLDENS.size + 2, 11) end
  Test.run(cases.push(heap).push(gifs).push(count))
end
