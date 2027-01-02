#!/usr/bin/env python3
"""Fail when a DLL that must be delay-loaded is listed as a static import of a PE file.

Usage: python scripts/check-imports.py <exe-or-dll> [<dll-name> ...]

RustiDrive must start without WinFsp installed, so `winfsp-x64.dll` may only appear in the
delay-load import directory, never in the regular import table (a hard import makes Windows
refuse to start the process with "winfsp-x64.dll was not found").
"""
import struct
import sys


def sections(data, opt, count):
    size = struct.unpack_from("<H", data, opt - 4)[0]
    out = []
    for i in range(count):
        _, _, vaddr, rawsize, rawptr = struct.unpack_from("<8sIIII", data, opt + size + 40 * i)
        out.append((vaddr, rawsize, rawptr))
    return out


def main():
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    path = sys.argv[1]
    forbidden = [d.lower() for d in sys.argv[2:]] or ["winfsp-x64.dll"]
    data = open(path, "rb").read()
    pe = struct.unpack_from("<I", data, 0x3C)[0]
    if data[pe : pe + 4] != b"PE\0\0":
        sys.exit(f"{path}: not a PE file")
    nsec = struct.unpack_from("<H", data, pe + 6)[0]
    opt = pe + 24
    magic = struct.unpack_from("<H", data, opt)[0]
    if magic != 0x20B:
        sys.exit(f"{path}: expected PE32+, found magic {magic:#x}")
    dirs = opt + 112
    secs = sections(data, opt, nsec)

    def offset(rva):
        for vaddr, rawsize, rawptr in secs:
            if vaddr <= rva < vaddr + max(rawsize, 1):
                return rva - vaddr + rawptr
        raise ValueError(f"RVA {rva:#x} is not in a section")

    def cstring(rva):
        start = offset(rva)
        return data[start : data.index(b"\0", start)].decode("latin-1")

    imports = []
    import_rva = struct.unpack_from("<I", data, dirs + 8)[0]
    if import_rva:
        pos = offset(import_rva)
        while True:
            _, _, _, name, _ = struct.unpack_from("<IIIII", data, pos)
            if name == 0:
                break
            imports.append(cstring(name))
            pos += 20

    delayed = []
    delay_rva = struct.unpack_from("<I", data, dirs + 13 * 8)[0]
    if delay_rva:
        pos = offset(delay_rva)
        while True:
            # ImgDelayDescr: grAttrs, rvaDLLName, rvaHmod, rvaIAT, rvaINT, rvaBoundIAT, ...
            _, name, _, _, _, bound, *_ = struct.unpack_from("<IIIIIIII", data, pos)
            if name == 0 and bound == 0:
                break
            delayed.append(cstring(module))
            pos += 32

    hard = [d for d in imports if d.lower() in forbidden]
    print(f"{path}: {len(imports)} imported DLLs, delay-loaded: {delayed or 'none'}")
    if hard:
        sys.exit(f"error: {', '.join(hard)} is a static import; it must be delay-loaded (app would not start without it)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
