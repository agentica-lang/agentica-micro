# Written by string_index_gen.py: String.length, at and slice on random
# texts and on texts the program builds, against the pinned C VM.
struct Probe
  s: String
  i: Int
  n: Int
  cut: Bool
end

def probe(p: Probe) -> Result[String]
  if p.cut
    return ok(p.s.slice(p.i, p.n))
  end
  return ok(p.s.at(p.i))
end

def attempt(s: String, i: Int, n: Int, cut: Bool) -> Void
  r = Task.await(Task.spawn(&probe, Probe(s: s, i: i, n: n, cut: cut)))
  if r.ok?
    puts("ok #{r.unwrap!}")
  else
    puts("error #{r.message}")
  end
end

def walk(s: String) -> Void
  n = s.length
  forward = ""
  i = 0
  while i < n
    forward = forward + s.at(i)
    i += 1
  end
  backward = ""
  j = n - 1
  while j >= 0
    backward = backward + s.slice(j, 1)
    j -= 1
  end
  puts("#{n} #{s.bytesize} #{forward == s} #{backward}")
  k = 0
  while k < n
    puts("#{k} #{s.at(k)} #{s.slice(k, n - k).length} #{s.slice(0, k)}")
    k += 7
  end
  attempt(s, -1, 0, false)
  attempt(s, n, 0, false)
  attempt(s, 9223372036854775807, 0, false)
  attempt(s, n, 0, true)
  attempt(s, n, 1, true)
  attempt(s, -1, 1, true)
  attempt(s, 0, n + 1, true)
  attempt(s, 1, -1, true)
  attempt(s, 9223372036854775807, 9223372036854775807, true)
end

def main() -> Void
  t0 = ""
  t1 = "ß"
  t2 = "a0a 0"
  t3 = " aa0 0aza0z0az000zzaaazzazzz0z0a aaaz0aa"
  t4 = "€̈中～é́€"
  t5 = "～～é 0中中äñ̈～éa中̈𐍈ñ0€zßazaañ ßß€a ñ̈zñ zß̈é z̈azz～€0  ̈́z0́  "
  t6 = "😀zz  z aß0a0a0aza0000z 00z aaza€a zz0zz zzzaa0azz ñzaa0a0 0 0az 0a0a 中a     z～000 za zz 00"
  t7 = "😀€̈中中～中～ß😀𐍈é😀̈0中 中😀ß～́ñ̈é𐍈 ～̈中́中é"
  walk(t0)
  walk(t1)
  puts("#{t1.at(0)} #{t1.slice(0, 1)}")
  walk(t2)
  puts("#{t2.at(2)} #{t2.slice(2, 1)}")
  puts("#{t2.at(3)} #{t2.slice(3, 2)}")
  puts("#{t2.at(3)} #{t2.slice(3, 1)}")
  puts("#{t2.at(3)} #{t2.slice(3, 2)}")
  puts("#{t2.at(4)} #{t2.slice(4, 1)}")
  walk(t3)
  puts("#{t3.at(21)} #{t3.slice(21, 13)}")
  puts("#{t3.at(21)} #{t3.slice(21, 12)}")
  puts("#{t3.at(32)} #{t3.slice(32, 6)}")
  puts("#{t3.at(39)} #{t3.slice(39, 1)}")
  puts("#{t3.at(6)} #{t3.slice(6, 1)}")
  puts("#{t3.at(22)} #{t3.slice(22, 10)}")
  puts("#{t3.at(22)} #{t3.slice(22, 2)}")
  puts("#{t3.at(2)} #{t3.slice(2, 6)}")
  puts("#{t3.at(14)} #{t3.slice(14, 24)}")
  puts("#{t3.at(38)} #{t3.slice(38, 2)}")
  puts("#{t3.at(22)} #{t3.slice(22, 9)}")
  puts("#{t3.at(28)} #{t3.slice(28, 0)}")
  walk(t4)
  puts("#{t4.at(6)} #{t4.slice(6, 0)}")
  puts("#{t4.at(1)} #{t4.slice(1, 0)}")
  puts("#{t4.at(1)} #{t4.slice(1, 0)}")
  puts("#{t4.at(2)} #{t4.slice(2, 3)}")
  puts("#{t4.at(4)} #{t4.slice(4, 0)}")
  puts("#{t4.at(1)} #{t4.slice(1, 3)}")
  puts("#{t4.at(3)} #{t4.slice(3, 3)}")
  walk(t5)
  puts("#{t5.at(12)} #{t5.slice(12, 22)}")
  puts("#{t5.at(17)} #{t5.slice(17, 41)}")
  puts("#{t5.at(17)} #{t5.slice(17, 26)}")
  puts("#{t5.at(32)} #{t5.slice(32, 3)}")
  puts("#{t5.at(28)} #{t5.slice(28, 10)}")
  puts("#{t5.at(17)} #{t5.slice(17, 7)}")
  puts("#{t5.at(19)} #{t5.slice(19, 14)}")
  puts("#{t5.at(34)} #{t5.slice(34, 14)}")
  puts("#{t5.at(9)} #{t5.slice(9, 15)}")
  puts("#{t5.at(51)} #{t5.slice(51, 1)}")
  puts("#{t5.at(33)} #{t5.slice(33, 19)}")
  puts("#{t5.at(0)} #{t5.slice(0, 41)}")
  walk(t6)
  puts("#{t6.at(41)} #{t6.slice(41, 26)}")
  puts("#{t6.at(11)} #{t6.slice(11, 23)}")
  puts("#{t6.at(26)} #{t6.slice(26, 23)}")
  puts("#{t6.at(53)} #{t6.slice(53, 37)}")
  puts("#{t6.at(87)} #{t6.slice(87, 3)}")
  puts("#{t6.at(16)} #{t6.slice(16, 62)}")
  puts("#{t6.at(9)} #{t6.slice(9, 26)}")
  puts("#{t6.at(58)} #{t6.slice(58, 13)}")
  puts("#{t6.at(66)} #{t6.slice(66, 0)}")
  puts("#{t6.at(89)} #{t6.slice(89, 0)}")
  puts("#{t6.at(28)} #{t6.slice(28, 22)}")
  puts("#{t6.at(19)} #{t6.slice(19, 54)}")
  walk(t7)
  puts("#{t7.at(30)} #{t7.slice(30, 3)}")
  puts("#{t7.at(32)} #{t7.slice(32, 1)}")
  puts("#{t7.at(30)} #{t7.slice(30, 0)}")
  puts("#{t7.at(26)} #{t7.slice(26, 5)}")
  puts("#{t7.at(11)} #{t7.slice(11, 6)}")
  puts("#{t7.at(6)} #{t7.slice(6, 11)}")
  puts("#{t7.at(30)} #{t7.slice(30, 1)}")
  puts("#{t7.at(6)} #{t7.slice(6, 15)}")
  puts("#{t7.at(31)} #{t7.slice(31, 1)}")
  puts("#{t7.at(19)} #{t7.slice(19, 9)}")
  puts("#{t7.at(10)} #{t7.slice(10, 4)}")
  puts("#{t7.at(24)} #{t7.slice(24, 9)}")
  walk(t1 + t2)
  walk(t2 + t4)
  walk(t4 + t2)
  walk(t5.slice(3, 20))
  walk(t5.slice(0, 1))
  walk((t2 + t5).slice(2, 9))
  walk(t5.upcase)
  walk(t6.reverse)
  walk(t4 * 3)
  walk("#{t2}#{t4}")
  walk(t5.at(1))
end
