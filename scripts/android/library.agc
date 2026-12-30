# What the build checks in libmicro_android.so, from the lines of llvm-readelf.

import Regex from "std/regex"

# At least one LOAD segment, each aligned to a power of two of at least 16 KB,
# for phones with 16 KB memory pages as well as 4 KB.
def check_alignment(headers: List[String]) -> Result[Void]
  loads = headers.filter { |line| line.strip.start_with?("LOAD ") }
  return error("no LOAD segment in libmicro_android.so") if loads.empty?

  for line in loads
    return error("LOAD alignment is not hex: #{line}") if !Regex.match?(line, /\s0x[0-9a-fA-F]+\s*$/)
    if !Regex.match?(line, /\s0x0*([48]000|[1248]0{4,})\s*$/)
      return error("LOAD alignment below 16 KB or not a power of two: #{line}")
    end
  end

  ok()
end

# "" when there is none.
def build_id(notes: List[String]) -> String
  label = "Build ID: "
  notes
    |> map(->(line) { line.strip })
    |> filter(->(line) { line.start_with?(label) })
    |> map(->(line) { line.replace(label, "") })
    |> join("\n")
end
