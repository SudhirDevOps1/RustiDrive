#!/usr/bin/env python3
"""Verify that the release executable carries the bundled frontend, not the dev server.

Usage: python scripts/check-bundle.py <exe> <frontend-dist-index.html>

Tauri embeds `build.devUrl` when the `custom-protocol` feature is off, so a release built
without it opens `http://localhost:1420` and shows "localhost refused to connect". The check
fails when the dev URL is present in the binary or when no bundled HTML document is found.
"""
import os
import re
import sys


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    exe, index = sys.argv[1], sys.argv[2]
    data = open(exe, "rb").read()
    problems = []
    for needle in (b"localhost:1420", b"127.0.0.1:1420"):
        if needle in data:
            problems.append(f"{needle.decode()} found in {exe} (build with --features custom-protocol)")
    html = open(index, encoding="utf-8").read()
    ids = re.findall(r'id="([^"]+)"', html)
    scripts = re.findall(r'src="([^"]+)"', html)
    markers = [m for m in ids + scripts if m]
    # Assets are embedded (optionally compressed); the index document is stored as-is.
    if not any(m.encode() in data or "<html" in data for m in markers):
        problems.append(f"no bundled index document marker from {index} found in {exe}")
    for p in problems:
        print("error: " + p)
    if problems:
        return 1
    print(f"{exe}: frontend bundle present, no dev-server URL")
    return 0


if __name__ == "__main__":
    sys.exit(main())
