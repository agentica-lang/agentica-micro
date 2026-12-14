"""Writes string-index.agc beside this file: `String.length`, `at` and
`slice` over random texts (ASCII, 2-, 3- and 4-byte characters, combining
marks, empty) and over texts the program builds (concatenation, slices,
`upcase`, `reverse`, `*`, interpolation), probed in order, backwards and at
random jumps, and out of range in a task so the error prints. The expected
output is what the pinned C VM prints for the compiled program; this script
only writes the program. `python3 string_index_gen.py` rewrites it."""
import os
import random

POOL = ["a", "z", "0", " ", "é", "ß", "ñ", "€", "～", "中", "\U0001F600",
        "\U00010348", "́", "̈"]
LIMIT = 2**63 - 1

rng = random.Random(37)


def text(n, ascii_share):
    return "".join(rng.choice(POOL[:4]) if rng.random() < ascii_share else rng.choice(POOL[4:])
                   for _ in range(n))


TEXTS = [""] + [text(n, share) for n, share in
                [(1, 0.0), (5, 1.0), (40, 1.0), (7, 0.0), (60, 0.5), (90, 0.9), (33, 0.1)]]
BUILT = [
    "t1 + t2",
    "t2 + t4",
    "t4 + t2",
    "t5.slice(3, 20)",
    "t5.slice(0, 1)",
    "(t2 + t5).slice(2, 9)",
    "t5.upcase",
    "t6.reverse",
    "t4 * 3",
    "\"#{t2}#{t4}\"",
    "t5.at(1)",
]


def main():
    out = [
        "# Written by string_index_gen.py: String.length, at and slice on random",
        "# texts and on texts the program builds, against the pinned C VM.",
        "struct Probe",
        "  s: String",
        "  i: Int",
        "  n: Int",
        "  cut: Bool",
        "end",
        "",
        "def probe(p: Probe) -> Result[String]",
        "  if p.cut",
        "    return ok(p.s.slice(p.i, p.n))",
        "  end",
        "  return ok(p.s.at(p.i))",
        "end",
        "",
        "def attempt(s: String, i: Int, n: Int, cut: Bool) -> Void",
        "  r = Task.await(Task.spawn(&probe, Probe(s: s, i: i, n: n, cut: cut)))",
        "  if r.ok?",
        "    puts(\"ok #{r.unwrap!}\")",
        "  else",
        "    puts(\"error #{r.message}\")",
        "  end",
        "end",
        "",
        "def walk(s: String) -> Void",
        "  n = s.length",
        "  forward = \"\"",
        "  i = 0",
        "  while i < n",
        "    forward = forward + s.at(i)",
        "    i += 1",
        "  end",
        "  backward = \"\"",
        "  j = n - 1",
        "  while j >= 0",
        "    backward = backward + s.slice(j, 1)",
        "    j -= 1",
        "  end",
        "  puts(\"#{n} #{s.bytesize} #{forward == s} #{backward}\")",
        "  k = 0",
        "  while k < n",
        "    puts(\"#{k} #{s.at(k)} #{s.slice(k, n - k).length} #{s.slice(0, k)}\")",
        "    k += 7",
        "  end",
        "  attempt(s, -1, 0, false)",
        "  attempt(s, n, 0, false)",
        f"  attempt(s, {LIMIT}, 0, false)",
        "  attempt(s, n, 0, true)",
        "  attempt(s, n, 1, true)",
        "  attempt(s, -1, 1, true)",
        "  attempt(s, 0, n + 1, true)",
        "  attempt(s, 1, -1, true)",
        f"  attempt(s, {LIMIT}, {LIMIT}, true)",
        "end",
        "",
        "def main() -> Void",
    ]
    for k, t in enumerate(TEXTS):
        out.append(f"  t{k} = \"{t}\"")
    for k, t in enumerate(TEXTS):
        out.append(f"  walk(t{k})")
        n = len(t)
        for _ in range(min(n, 12)):
            i = rng.randrange(n)
            m = rng.randrange(n - i + 1)
            out.append(f"  puts(\"#{{t{k}.at({i})}} #{{t{k}.slice({i}, {m})}}\")")
    for b in BUILT:
        out.append(f"  walk({b})")
    out.append("end")
    path = os.path.join(os.path.dirname(os.path.abspath(__file__)), "string-index.agc")
    with open(path, "w", encoding="utf-8") as f:
        f.write("\n".join(out) + "\n")


main()
