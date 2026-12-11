"""Writes hash.tsv, map.tsv and set.tsv beside this file. hash.tsv has the hash of Int
and String keys: the finalizer of MurmurHash3 after an XOR with the key, and
SipHash-1-3 of the bytes with the String domain, both written again here from
their definitions on Python integers. map.tsv has scripts of `put` and
`delete` on keys of both kinds and the entries after each script, from a
Python dict, which keeps the order of first insertion: a repeated key keeps
its place and a key deleted and put again goes last. `python3 map_peer.py`
rewrites the files. set.tsv has `Set.*` on lists of keys with repeats: a
Python dict keeps the order of first insertion, as a Set does."""
import os

M64 = 2**64 - 1
KEY = (0x0123456789ABCDEF, 0xFEDCBA9876543210)
STRING_DOMAIN = 5


def int_hash(n):
    x = (n & M64) ^ KEY[0]
    x ^= x >> 33
    x = (x * 0xFF51AFD7ED558CCD) & M64
    x ^= x >> 33
    x = (x * 0xC4CEB9FE1A85EC53) & M64
    return x ^ (x >> 33)


def rotl(x, b):
    return ((x << b) | (x >> (64 - b))) & M64


def siphash13(domain, data):
    v = [0x736F6D6570736575 ^ KEY[0], 0x646F72616E646F6D ^ KEY[1],
         0x6C7967656E657261 ^ KEY[0], 0x7465646279746573 ^ KEY[1]]

    def rnd():
        v0, v1, v2, v3 = v
        v0 = (v0 + v1) & M64; v1 = rotl(v1, 13) ^ v0; v0 = rotl(v0, 32)
        v2 = (v2 + v3) & M64; v3 = rotl(v3, 16) ^ v2
        v0 = (v0 + v3) & M64; v3 = rotl(v3, 21) ^ v0
        v2 = (v2 + v1) & M64; v1 = rotl(v1, 17) ^ v2; v2 = rotl(v2, 32)
        v[:] = [v0, v1, v2, v3]

    def block(m):
        v[3] ^= m
        rnd()
        v[0] ^= m

    block(domain)
    full = len(data) - len(data) % 8
    for i in range(0, full, 8):
        block(int.from_bytes(data[i:i + 8], "little"))
    block((len(data) << 56) | int.from_bytes(data[full:], "little"))
    v[2] ^= 0xFF
    rnd(); rnd(); rnd()
    return v[0] ^ v[1] ^ v[2] ^ v[3]


def key_text(k):
    return "i%d" % k if isinstance(k, int) else "s" + k.encode().hex()


def hash_of(k):
    return int_hash(k) if isinstance(k, int) else siphash13(STRING_DOMAIN, k.encode())


INTS = [-2**63, -2**63 + 1, -1, 0, 1, 2, 31, 32, 33, 1023, 1024, 2**32, 2**63 - 1]
STRINGS = ["", "a", "b", "ab", "abcdefg", "abcdefgh", "abcdefghi", "héllo", "あい",
           "x" * 16, "x" * 17, "\U0001F600"]

here = os.path.dirname(os.path.abspath(__file__))
lines = ["# KEY %x %x, string domain %d" % (KEY[0], KEY[1], STRING_DOMAIN),
         "# key (i<int> or s<hex of the UTF-8 bytes>), then its hash in hex"]
for k in INTS + STRINGS:
    lines.append("%s\t%016x" % (key_text(k), hash_of(k)))
open(os.path.join(here, "hash.tsv"), "w").write("\n".join(lines) + "\n")


class Rng:
    def __init__(self, seed):
        self.x = seed

    def next(self, n):
        self.x = (self.x * 6364136223846793005 + 1442695040888963407) & M64
        return (self.x >> 33) % n


def script(seed, steps, space, delete_per_ten):
    rng = Rng(seed)
    keys = [(i * 7919 - space) if i % 3 else "k%d" % i for i in range(space)]
    model, ops = {}, []
    for step in range(steps):
        k = keys[rng.next(space)]
        if rng.next(10) < delete_per_ten:
            ops.append("d" + key_text(k))
            model.pop(k, None)
        else:
            ops.append("p%s=%d" % (key_text(k), step))
            model[k] = step
    return ops, model


lines = ["# ops: p<key>=<value> puts, d<key> deletes; then the entries after them in order as key=value",
         "# a repeated key keeps its place; a key deleted and put again goes last"]
for seed, steps, space, dels in [(1, 40, 6, 3), (2, 200, 40, 3), (3, 500, 40, 6), (4, 600, 400, 2),
                                 (5, 2000, 150, 5), (6, 3000, 1500, 4), (7, 300, 5, 8)]:
    ops, model = script(seed, steps, space, dels)
    lines.append(" ".join(ops) + "\t" + " ".join("%s=%d" % (key_text(k), v) for k, v in model.items()))
open(os.path.join(here, "map.tsv"), "w").write("\n".join(lines) + "\n")


def keys_text(ks):
    return " ".join(key_text(k) for k in ks) or "-"


def uniq(ks):
    return list(dict.fromkeys(ks))


UNIVERSE = [0, 1, -1, 2**63 - 1, 7, 33, "", "a", "b", "ab", "h\u00e9", "x" * 20]
lines = ["# a, b, x, then new(a), empty?(new(a)), add, delete and include? of x on new(a), and union, intersection, difference, subset? of new(a), new(b)",
         "# a key is i<int> or s<hex of the UTF-8 bytes>; - is an empty list; the sets are in order of first insertion"]
rng = Rng(11)
for _ in range(60):
    a = [UNIVERSE[rng.next(12)] for _ in range(rng.next(10))]
    b = [UNIVERSE[rng.next(12)] for _ in range(rng.next(10))]
    sa, sb = uniq(a), uniq(b)
    x = UNIVERSE[rng.next(12)]
    cells = [keys_text(a), keys_text(b), key_text(x), keys_text(sa), str(not sa).lower(),
             keys_text(uniq(sa + [x])), keys_text([k for k in sa if k != x]), str(x in sa).lower(),
             keys_text(uniq(sa + sb)), keys_text([k for k in sa if k in sb]),
             keys_text([k for k in sa if k not in sb]), str(all(k in sb for k in sa)).lower()]
    lines.append("\t".join(cells))
open(os.path.join(here, "set.tsv"), "w").write("\n".join(lines) + "\n")
