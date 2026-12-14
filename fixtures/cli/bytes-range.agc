def main() -> Void
  wire = "12ab".bytes
  puts(wire.to_i(0, 2))
  puts(wire.to_i(3, 2))
end
