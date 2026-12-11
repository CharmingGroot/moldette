"""Writes the case mappings of the `lowercase` and `uppercase` ops (#209).

The mappings are the full case mappings of the Unicode Character Database
without conditions: the simple mappings of UnicodeData.txt, replaced by the
unconditional mappings of SpecialCasing.txt. Final_Sigma, the one condition
the ops apply, is written as its own line. The properties Cased and
Case_Ignorable that Final_Sigma needs are taken from `unicode.bin`, the tables
of `regex-syntax`, so that both come from the same Unicode version.

Usage: generate_case_tables.py UCD_DIR

UCD_DIR holds UnicodeData.txt and SpecialCasing.txt of the Unicode version of
the tables of `regex-syntax`, from https://www.unicode.org/Public/<version>/ucd/.
The script writes `case.tsv` next to itself and the same tables as Rust
source to `rust/crates/moldette-mapper/src/case_tables.rs`.

Lines of `case.tsv`, with code points in hexadecimal:
- `unicode <version>`
- `lower <code point> <mapping>` and `upper <code point> <mapping>`, where the
  mapping is one or more code points separated by spaces, for each character
  whose mapping is not itself
- `final_sigma <code point> <mapping>`, the lowercase mapping of the
  character at the end of a word
- `cased <start> <end>` and `case_ignorable <start> <end>`, ranges of the
  properties
"""

import pathlib
import re
import struct
import sys

HERE = pathlib.Path(__file__).resolve().parent
RUST = HERE.parents[2] / "rust" / "crates" / "moldette-mapper" / "src" / "case_tables.rs"


def ucd_version(path):
    first = path.read_text(encoding="utf-8").splitlines()[0]
    return re.fullmatch(r"# SpecialCasing-(\d+\.\d+\.\d+)\.txt", first)[1]


def simple_mappings(path):
    lower, upper = {}, {}
    for line in path.read_text(encoding="utf-8").splitlines():
        fields = line.split(";")
        code = int(fields[0], 16)
        if fields[12]:
            upper[code] = [int(fields[12], 16)]
        if fields[13]:
            lower[code] = [int(fields[13], 16)]
    return lower, upper


def special_mappings(path, lower, upper):
    final_sigma = None
    for line in path.read_text(encoding="utf-8").splitlines():
        data = line.split("#", 1)[0].strip()
        if not data:
            continue
        fields = [field.strip() for field in data.split(";")]
        code = int(fields[0], 16)
        to_lower = [int(c, 16) for c in fields[1].split()]
        to_upper = [int(c, 16) for c in fields[3].split()]
        condition = fields[4] if len(fields) > 4 else ""
        if condition == "Final_Sigma":
            final_sigma = (code, to_lower)
        elif not condition:
            lower[code] = to_lower
            upper[code] = to_upper
    return final_sigma


def read_ranges(path, names):
    data = path.read_bytes()
    assert data[:4] == b"MRU1", "unicode.bin has an unknown format"
    pos = 4

    def varint():
        nonlocal pos
        value, shift = 0, 0
        while True:
            byte = data[pos]
            pos += 1
            value |= (byte & 0x7F) << shift
            shift += 7
            if byte < 0x80:
                return value

    (count,) = struct.unpack_from(">H", data, pos)
    pos += 2
    found = {}
    for _ in range(count):
        (length,) = struct.unpack_from(">H", data, pos)
        name = data[pos + 2 : pos + 2 + length].decode("utf-8")
        pos += 2 + length
        ranges, previous = [], 0
        for _ in range(varint()):
            start = previous + varint()
            end = start + varint()
            ranges.append((start, end))
            previous = end
        if name in names:
            found[names[name]] = ranges
    return found


def hexes(codes):
    return " ".join(f"{c:04X}" for c in codes)


def rust_char(code):
    return f"'\\u{{{code:x}}}'"


def rust_str(codes):
    return '"' + "".join(f"\\u{{{c:x}}}" for c in codes) + '"'


def main():
    ucd = pathlib.Path(sys.argv[1])
    version = ucd_version(ucd / "SpecialCasing.txt")
    lower, upper = simple_mappings(ucd / "UnicodeData.txt")
    final_sigma = special_mappings(ucd / "SpecialCasing.txt", lower, upper)
    properties = read_ranges(HERE / "unicode.bin", {"bool:Cased": "cased", "bool:Case_Ignorable": "case_ignorable"})
    tables = {
        "lower": sorted((c, m) for c, m in lower.items() if m != [c]),
        "upper": sorted((c, m) for c, m in upper.items() if m != [c]),
    }

    lines = [f"unicode {version}"]
    for name, entries in tables.items():
        lines += [f"{name} {c:04X} {hexes(m)}" for c, m in entries]
    lines.append(f"final_sigma {final_sigma[0]:04X} {hexes(final_sigma[1])}")
    for name in ("cased", "case_ignorable"):
        lines += [f"{name} {start:04X} {end:04X}" for start, end in properties[name]]
    (HERE / "case.tsv").write_text("\n".join(lines) + "\n", encoding="utf-8")

    rust = [
        f"// Written by specification/reference-cases/unicode/generate_case_tables.py from Unicode {version}; see #209.",
    ]
    for name, entries in tables.items():
        rust.append(f"pub(crate) const {name.upper()}: &[(char, &str)] = &[")
        rust += [f"    ({rust_char(c)}, {rust_str(m)})," for c, m in entries]
        rust.append("];")
    rust.append(f"pub(crate) const FINAL_SIGMA: (char, &str) = ({rust_char(final_sigma[0])}, {rust_str(final_sigma[1])});")
    for name in ("cased", "case_ignorable"):
        rust.append(f"pub(crate) const {name.upper()}: &[(char, char)] = &[")
        rust += [f"    ({rust_char(start)}, {rust_char(end)})," for start, end in properties[name]]
        rust.append("];")
    RUST.write_text("\n".join(rust) + "\n", encoding="utf-8")
    print(f"Unicode {version}: {len(tables['lower'])} lower, {len(tables['upper'])} upper")


if __name__ == "__main__":
    main()
