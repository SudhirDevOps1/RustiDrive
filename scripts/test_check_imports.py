"""Self-test for scripts/check-imports.py using a synthetic PE32+ file (no Windows needed).

Run: python3 -I scripts/test_check_imports.py
"""
import os
import struct
import subprocess
import sys
import tempfile

CHECK = os.path.join(os.path.dirname(os.path.abspath(__file__)), "check-imports.py")
SEC_VA = 0x1000
FILE_OFF = 0x400


def build(delay: bool) -> bytes:
    data = bytearray(0x2000)
    k_name, w_name = SEC_VA + 0x100, SEC_VA + 0x120
    data[0x100:0x100 + 13] = b"kernel32.dll\0"
    data[0x120:0x120 + 14] = b"winfsp-x64.dll\0"
    struct.pack_into("<IIIII", data, 0, 0, 0, 0, k_name, 0)
    if not delay:
        # Bad build: WinFsp sits in the static import table.
        struct.pack_into("<IIIII", data, 20, 0, 0, 0, w_name, 0)
    hdr = bytearray(0x400)
    struct.pack_into("<I", hdr, 0x3C, 0x80)
    hdr[0x80:0x84] = b"PE\0\0"
    struct.pack_into("<H", hdr, 0x86, 1)  # NumberOfSections
    struct.pack_into("<H", hdr, 0x94, 240)  # SizeOfOptionalHeader
    opt = 0x98
    struct.pack_into("<H", hdr, opt, 0x20B)
    struct.pack_into("<I", hdr, opt + 108, 16)
    struct.pack_into("<II", hdr, opt + 112 + 8, SEC_VA, 40)  # import directory
    if delay:
        struct.pack_into("<IIIIIIII", data, 0x200, 0, w_name, 0, 0, 0, 0, 0, 0)
        struct.pack_into("<IIIIIIII", data, 0x220, 0, 0, 0, 0, 0, 0, 0, 0)
        struct.pack_into("<II", hdr, opt + 112 + 13 * 8, SEC_VA + 0x200, 64)
    so = opt + 240
    hdr[so:so + 8] = b".rdata\0\0"
    struct.pack_into("<IIII", hdr, so + 8, 0x2000, SEC_VA, 0x2000, FILE_OFF)
    return bytes(hdr) + bytes(data)


def run(path: str):
    r = subprocess.run([sys.executable, "-I", CHECK, path, "winfsp-x64.dll"], capture_output=True, text=True)
    return r.returncode, (r.stdout + r.stderr).strip().splitlines()[-1]


def main() -> int:
    bad = 0
    with tempfile.TemporaryDirectory() as d:
        for delay, expected in ((True, 0), (False, 1)):
            p = os.path.join(d, "synth.exe")
            with open(p, "wb") as f:
                f.write(build(delay))
            code, last = run(p)
            ok = code == expected and ("delay-loaded: ['winfsp-x64.dll']" in last) == delay
            bad += not ok
            print(f"delay={delay}: exit {code} (expected {expected}) -> {last} {'OK' if ok else 'FAIL'}")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
