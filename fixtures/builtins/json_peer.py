"""Generate JSON parser rows with Python's JSON decoder."""

import json
import random
import struct
from pathlib import Path


def document(rng: random.Random, depth: int) -> object:
    """Generate a bounded document from varied JSON values."""
    strings = ["", "a", "Z", "é", "𝔸", "😀", "𠀀", "\U0010ffff", 'quote"\\', "\x00\r\n\t"]
    if depth:
        match rng.randrange(4):
            case 0:
                return [document(rng, depth - 1) for _ in range(rng.randrange(5))]
            case 1:
                return {
                    rng.choice(strings): document(rng, depth - 1)
                    for _ in range(rng.randrange(7))
                }
    return rng.choice(
        [
            None,
            False,
            True,
            rng.choice(strings),
            rng.randint(-10**30, 10**30),
            rng.uniform(-1e100, 1e100),
            -0.0,
            0,
            1,
            -8,
        ]
    )


def projection(value: object) -> str:
    """Preserve node kinds, Float bits, and first insertion order."""
    match value:
        case None:
            return "n"
        case bool():
            return "t" if value else "f"
        case int():
            tag = "i" if -(1 << 63) <= value < 1 << 63 else "b"
            return f"{tag}{value}"
        case float():
            return "d" + struct.pack(">d", value).hex()
        case str():
            return "s" + value.encode().hex()
        case list():
            return "[" + ",".join(map(projection, value)) + "]"
        case dict():
            return "{" + ",".join(
                f"{projection(key)}:{projection(item)}" for key, item in value.items()
            ) + "}"
        case _:
            raise TypeError(type(value))


def main() -> None:
    """Write the differential table beside the generator."""
    rng = random.Random(1744)
    numbers = [
        "-0", "-0.0", "-0e5", "0e9999999999999999999999", "-1e-500",
        "2.4703282292062327e-324", "2.4703282292062328e-324",
        "3.839223843572815e-239", "1.7976931348623157e308",
        "9223372036854775807", "9223372036854775808", "-9223372036854775808",
        "-9223372036854775809", "18446744073709551616", "9007199254740993",
        "9007199254740993.0", "1.00000000000000011102230246251565404236316680908203125",
        "1" + 1200 * "0" + "e-1200",
    ]
    documents = numbers + [
        r'{"z":0,"a":1,"z":[true,{"z":null,"z":"\ud835\udd38"}],"\u0000":"\b\f\/"}',
        '{"z":0,"b":1,"c":2,"d":3,"e":4,"f":5,"g":6,"h":7,"i":8,"a":9,"z":10}',
    ]
    for _ in range(75):
        value = document(rng, 4)
        documents.append(json.dumps(value, ensure_ascii=rng.choice([True, False])))
    rows = (f"{text}\t{projection(json.loads(text))}\n" for text in documents)
    Path(__file__).with_name("json.tsv").write_text("".join(rows), encoding="utf-8")


if __name__ == "__main__":
    main()
