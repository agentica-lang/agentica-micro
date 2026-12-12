import re
import sys
from pathlib import Path


def entries(vm):
    for source in vm.glob("*.c"):
        for table in re.findall(
            r"const agc_builtin \w+\[\] = \{(.*?)\n\};", source.read_text(), re.S
        ):
            table = table.replace("AGC_NATIVE_CALL", '"Native.call"')
            rows = re.findall(r'\{"([^"]+)", (\d+),', table)
            assert len(rows) == table.count("{"), source
            for key, arity in rows:
                yield key, int(arity)
            for macro, key in [
                ("INTERPOLATED_ROW", "String.interpolated.bytes"),
                ("CONCAT_ROW", "Bytes.concat.parts"),
            ]:
                for arity in re.findall(macro + r"\((\d+)\)", table):
                    yield key, int(arity)


catalog = set(entries(Path(sys.argv[1]) / "vm"))
profile = Path("fixtures/conformance/PROFILE").read_text().splitlines()
for line in profile:
    if line and not line.startswith("#"):
        key, arity = line.rsplit("/", 1)
        catalog.remove((key, int(arity)))

rows = "".join(f'    ("{key}", {arity}),\n' for key, arity in sorted(catalog))
Path("crates/core/builtins/src/outside.rs").write_text(
    'pub(super) const OUTSIDE: &[(&str, u32)] = &[\n' + rows + '];\n'
)
