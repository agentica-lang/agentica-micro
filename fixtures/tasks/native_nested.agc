def main() -> Void
  rows = [1, 2].map do |x|
    [3, 4].map do |y|
      "#{x}:#{y}:#{IO.gets().unwrap!}"
    end
  end
  puts(rows.inspect)
end
