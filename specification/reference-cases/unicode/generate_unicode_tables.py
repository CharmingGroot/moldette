"""Writes the Unicode tables of the Rust `regex-syntax` crate.

An implementation that does not use `regex-syntax`, such as the Kotlin regex
module, reads these tables for classes such as `\\w` and `\\p{Greek}` and for
case-insensitive matching, so that it matches the same characters as the
reference implementation.

Usage: generate_unicode_tables.py REGEX_SYNTAX_SRC OUTPUT

REGEX_SYNTAX_SRC is the `src` directory of the `regex-syntax` version locked in
`rust/Cargo.lock`, for example from `~/.cargo/registry/src`. The version is
written next to OUTPUT as `regex-syntax.version`.
"""

import pathlib
import re
import struct
import sys

CHAR = r"'(?:\\u\{[0-9a-fA-F]+\}|\\[0tnr'\\\"]|[^'\\])'"
PAIR = re.compile(r"\((" + CHAR + r"),\s*(" + CHAR + r")\)")
STRING_PAIR = re.compile(r'\("((?:[^"\\]|\\.)*)",\s*"((?:[^"\\]|\\.)*)"\)')
NAMED_TABLE = re.compile(r'\("([^"]+)",\s*([A-Z0-9_]+)\)')
ESCAPES = {"0": 0, "t": 9, "n": 10, "r": 13, "'": 39, "\\": 92, '"': 34}

# Tables whose `BY_NAME` lists one set of characters per value, by prefix.
NAMED = {
    "general_category.rs": "gc",
    "script.rs": "sc",
    "script_extension.rs": "scx",
    "property_bool.rs": "bool",
    "age.rs": "age",
    "grapheme_cluster_break.rs": "gcb",
    "sentence_break.rs": "sb",
    "word_break.rs": "wb",
}
PERL = {
    ("perl_word.rs", "PERL_WORD"): "perl:word",
    ("perl_decimal.rs", "DECIMAL_NUMBER"): "perl:digit",
    ("perl_space.rs", "WHITE_SPACE"): "perl:space",
}


def char(literal):
    body = literal[1:-1]
    if body.startswith("\\u{"):
        return int(body[3:-1], 16)
    if body.startswith("\\"):
        return ESCAPES[body[1]]
    return ord(body)


def consts(text):
    """Maps each `pub const NAME: &'static [(char, char)]` to its ranges."""
    found = {}
    for match in re.finditer(r"pub const ([A-Z0-9_]+): &'static \[\(char, char\)\] =\s*&\[(.*?)\];", text, re.S):
        found[match[1]] = [(char(a), char(b)) for a, b in PAIR.findall(match[2])]
    return found


def varint(value):
    out = bytearray()
    while True:
        byte = value & 0x7F
        value >>= 7
        if value:
            out.append(byte | 0x80)
        else:
            out.append(byte)
            return bytes(out)


def utf(text):
    data = text.encode("utf-8")
    return struct.pack(">H", len(data)) + data


def ranges_block(name, ranges):
    out = bytearray(utf(name))
    out += varint(len(ranges))
    previous = 0
    for start, end in ranges:
        assert start >= previous and end >= start, name
        out += varint(start - previous) + varint(end - start)
        previous = end
    return bytes(out)


def main():
    src = pathlib.Path(sys.argv[1]) / "unicode_tables"
    tables = []
    for file, prefix in NAMED.items():
        text = (src / file).read_text(encoding="utf-8")
        ranges = consts(text)
        by_name = re.search(r"pub const BY_NAME:.*?= &\[(.*?)\];", text, re.S)[1]
        for name, const in NAMED_TABLE.findall(by_name):
            tables.append(ranges_block(f"{prefix}:{name}", ranges[const]))
    for (file, const), name in PERL.items():
        tables.append(ranges_block(name, consts((src / file).read_text(encoding="utf-8"))[const]))

    maps = []
    names = (src / "property_names.rs").read_text(encoding="utf-8")
    maps.append(("names", STRING_PAIR.findall(names)))
    values = (src / "property_values.rs").read_text(encoding="utf-8")
    for match in re.finditer(r'\(\s*"([^"]+)",\s*&\[(.*?)\],\s*\)', values, re.S):
        maps.append((f"values:{match[1]}", STRING_PAIR.findall(match[2])))

    folding = []
    text = (src / "case_folding_simple.rs").read_text(encoding="utf-8")
    for match in re.finditer(r"\((" + CHAR + r"),\s*&\[(.*?)\]\)", text, re.S):
        folding.append((char(match[1]), [char(c) for c in re.findall(CHAR, match[2])]))

    out = bytearray(b"MRU1")
    out += struct.pack(">H", len(tables))
    for block in tables:
        out += block
    out += struct.pack(">H", len(maps))
    for name, pairs in maps:
        out += utf(name) + varint(len(pairs))
        for key, value in pairs:
            out += utf(key) + utf(value)
    out += varint(len(folding))
    for c, mapped in folding:
        out += varint(c) + varint(len(mapped))
        for m in mapped:
            out += varint(m)
    output = pathlib.Path(sys.argv[2])
    output.write_bytes(bytes(out))
    version = re.fullmatch(r"regex-syntax-(.+)", pathlib.Path(sys.argv[1]).resolve().parent.name)[1]
    (output.parent / "regex-syntax.version").write_text(version + "\n", encoding="utf-8")
    print(f"{len(tables)} tables, {len(maps)} maps, {len(folding)} folds, {len(out)} bytes")


if __name__ == "__main__":
    main()
