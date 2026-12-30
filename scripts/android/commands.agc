# Starts the programs of the build. A failure keeps the exit code of the
# program, for `finish`.

# Sets `code` as the exit code of the build.
def failed[T](message: String, code: Int = 1) -> Result[T] = error(message, kind: FAILED, code: code)

# The variable, or "" when it is not set.
def env(name: String) -> String = System.env(name).unwrap_or("")

# A variable that the build cannot do without: the recipes set all but HOME.
def required(name: String) -> Result[String]
  value = env(name)
  return failed("the variable #{name} is not set") if value == ""

  ok(value)
end

# Runs it on the terminal of the build. It gets no input.
def run(command: String, args: List[String], dir: String = ".") -> Result[Void]
  IO.flush()
  p = try started(command, Process.spawn_group(command, args, dir))
  finished(command, try Process.wait(p, NO_LIMIT_MS))
end

# As `run`, with more variables, each `NAME=value`. They are arguments of `env`,
# which every user of the machine can read: nothing secret.
def run_with(vars: List[String], command: String, args: List[String]) -> Result[Void]
  IO.flush()
  p = try started("env", Process.spawn_group("env", vars + [command] + args))
  finished(command, try Process.wait(p, NO_LIMIT_MS))
end

# Runs it and gives the lines of its stdout.
def lines(command: String, args: List[String], dir: String = ".") -> Result[List[String]]
  p = try started(command, Process.spawn(command, args, Process.Options(chdir: dir)))
  try Process.close_stdin(p, NO_LIMIT_MS)
  found: List[String] = []
  line = Process.read_line(p, NO_LIMIT_MS)
  while line.ok?
    found = found.push(try line)
    line = Process.read_line(p, NO_LIMIT_MS)
  end

  case line
    error(e) if !e.is_a?("process.eof") -> return error("cannot read #{command}: #{e.message}")
    _ -> try finished(command, try Process.wait(p, NO_LIMIT_MS))
  end

  ok(found)
end

# Runs it with more variables, which no other program sees, and shows its stdout
# only when it fails.
def run_quietly(command: String, args: List[String], env: Map[String, String] = {}) -> Result[Void]
  p = try started(command, Process.spawn_captured(command, args, Process.Options(env: env)))
  try Process.close_stdin(p, NO_LIMIT_MS)
  output = try Process.output(p, NO_LIMIT_MS)
  code = try Process.wait(p, NO_LIMIT_MS)
  if code != 0 and output.stdout != ""
    IO.warn(output.stdout.strip)
  end

  if output.stderr != ""
    IO.warn(output.stderr.strip)
  end

  finished(command, code)
end

# Ends the build with what its steps gave.
def finish(result: Result[Void]) -> Void
  case result
    ok(_) -> System.exit(0)
    error(e) ->
      IO.warn(e.message)
      # The code of any other error is one of the system, and not for us.
      code = 1
      if e.is_a?(FAILED)
        code = e.code.unwrap_or(1)
      end

      System.exit(code)
  end
end

private

# A week: a first build or a slow download takes as long as it needs.
NO_LIMIT_MS = 604_800_000
FAILED = "build.failed"
NOT_FOUND = 127

def started(command: String, start: Result[Process]) -> Result[Process]
  case start
    ok(p) -> ok(p)
    error(e) -> error("cannot start #{command}: #{e.message}", kind: FAILED, code: NOT_FOUND)
  end
end

def finished(command: String, code: Int) -> Result[Void]
  if code == 0
    ok()
  else
    failed("#{command} failed with exit code #{code}", code)
  end
end
