#!/usr/bin/env python3
"""Repairs 64-bit Windows programs that were linked by GNU ld (MinGW), in place.

GNU ld 2.41.90 writes a 32-bit base relocation for every offset of a thread-local variable. Such an
offset is not an address. Windows loads programs at a random address, adds the distance to these
offsets, and the program ends with an access violation (0xC0000005) before main() runs. Wine loads
programs at their preferred address, so the error does not show there.

This script turns those entries into padding. It changes nothing when it finds a 32-bit relocation that
is not a thread-local offset, and nothing when there is nothing to repair. Programs built on Windows
with the MSVC toolchain do not need it.

Usage: fix-mingw-relocations.py [--check] program.exe ...
"""
import struct
import sys

PADDING, HIGHLOW = 0, 3
RELOCATIONS, TLS = 5, 9


def repair(path, check_only):
    with open(path, "rb") as file:
        image = bytearray(file.read())
    pe = struct.unpack_from("<I", image, 0x3C)[0]
    section_count, optional_size = struct.unpack_from("<H12xH", image, pe + 6)
    optional = pe + 24
    if image[pe:pe + 4] != b"PE\0\0" or struct.unpack_from("<H", image, optional)[0] != 0x20B:
        raise ValueError("not a 64-bit Windows program")
    sections = [struct.unpack_from("<IIII", image, optional + optional_size + 40 * i + 8) for i in range(section_count)]

    def offset(rva):
        for _, start, raw_size, raw in sections:
            if start <= rva < start + raw_size:
                return rva - start + raw
        raise ValueError(f"address {rva:#x} is not in the file")

    def directory(index):
        return struct.unpack_from("<II", image, optional + 112 + 8 * index)

    start, size = directory(RELOCATIONS)
    entries, at = [], offset(start) if size else 0
    end = at + size
    while at < end:
        page, block = struct.unpack_from("<II", image, at)
        if block < 8:
            raise ValueError("the relocation table is damaged")
        for entry in range(at + 8, at + block, 2):
            value = struct.unpack_from("<H", image, entry)[0]
            if value >> 12 == HIGHLOW:
                entries.append((entry, page + (value & 0xFFF)))
        at += block
    if not entries:
        return 0

    tls_start, tls_end = struct.unpack_from("<QQ", image, offset(directory(TLS)[0]))
    for _, target in entries:
        value = struct.unpack_from("<I", image, offset(target))[0]
        if value >= tls_end - tls_start:
            raise ValueError(f"the 32-bit relocation at {target:#x} is not a thread-local offset")
    if not check_only:
        for entry, _ in entries:
            struct.pack_into("<H", image, entry, PADDING << 12)
        with open(path, "wb") as file:
            file.write(image)
    return len(entries)


def main():
    arguments = sys.argv[1:]
    check_only = "--check" in arguments
    paths = [a for a in arguments if a != "--check"]
    if not paths:
        sys.exit(__doc__)
    broken = 0
    for path in paths:
        try:
            count = repair(path, check_only)
        except (ValueError, struct.error, OSError) as error:
            sys.exit(f"{path}: {error}")
        broken += count
        print(f"{path}: {count} wrong relocations{'' if check_only or not count else ' removed'}")
    if check_only and broken:
        sys.exit(1)


if __name__ == "__main__":
    main()
