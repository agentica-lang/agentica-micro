def show(result: Result[Int]) -> Void
  case result
    ok(n) -> puts(n)
    error(e) -> puts("#{e.kind} #{e.location}: #{e.message}")
  end
end

def main() -> Void
  show("+007".to_i)
  show("-9223372036854775808".to_i)
  show("1_000".to_i)
  show(" \t1".to_i)
  show("0x10".to_i)
  show("9223372036854775808".to_i)
  show((-1.75).to_i)
  show((-9223372036854775808.0).to_i)
  show(9223372036854775808.0.to_i)
  inf = 1e308 * 10.0
  show(inf.to_i)
  show((-inf).to_i)
  show((inf - inf).to_i)
end
