def main() -> Void
  text = "0123456789abcdef" * 512
  data = text.bytes
  digits = ("9" * 18).bytes
  both = data + data
  parts = Bytes.concat([data, data, data])
  joined = Bytes.concat([data, both])
  said = "#{text}-#{text}".bytes
  puts(both.length + parts.length + joined.length + said.length)
  puts(data.slice(100, 4000).length + data.take(5000).length + data.drop(10).length)
  puts(data.index(255, 0).some? || data.index(102, 3000).some?)
  puts(digits.to_i(0, 18))
  puts(data.to_a.size)
  puts(String.from_bytes(data).unwrap!.length)
  puts(data == both.take(8192))
  puts(Bytes.from_list(data.to_a).unwrap!.length)
end
