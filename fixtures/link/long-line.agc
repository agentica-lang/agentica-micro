# A line with no end, longer than what a VM holds back.
host module Link
  def cores() -> Int
end

def main() -> Void
  puts(Link.cores() > 0)
  for i in 10000...60000
    print("#{i} ")
  end
end
