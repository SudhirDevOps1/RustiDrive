#!/usr/bin/env python3
"""Verify that the release executable carries the bundled frontend, not the dev server.

Usage: python scripts/check-bundle.py <exe> <frontend-dist-index.html>

A release built without the `custom-protocol` feature embeds no frontend and opens
`http://localhost:1420` instead, which shows "localhost refused to connect". The check fails
when an asset referenced by the built index.html is not embedded in the binary.
"""
import re
import sys


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    exe, index = sys.argv[1], sys.argv[2]
    data = open(exe, "rb").read()
    problems = []
    html = open(index, encoding="utf-8").read()
    # Tauri embeds the whole config (including build.devUrl) in every build, so the dev URL
    # string alone proves nothing. What differs: a production build embeds the frontend files
    # and keeps their paths as asset keys; a dev build embeds no assets at all.
    assets = re.findall(r'(?:src|href)="(/?assets/[^"]+)"', html)
    if not assets:
        problems.append(f"{index} references no bundled assets; unexpected build output")
    for name in assets:
        if name.lstrip("/").encode() not in data:
            problems.append(f"frontend asset {name} is not embedded in {exe} (build with --features custom-protocol)")
    for p in problems:
        print("error: " + p)
    if problems:
        return 1
    print(f"{exe}: {len(assets)} frontend assets embedded")
    return 0


if __name__ == "__main__":
    sys.exit(main())
