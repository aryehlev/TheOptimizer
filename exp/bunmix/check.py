#!/usr/bin/env python3
"""check.py <bunmix.txt>: does the library write what Bun's own build writes?

Compares, per set and level, the total output size of who=bunlib (Bun's
compressor as a library, with codes of each payload's own) with that of
who=bun-libdeflate (Bun.gzipSync in the canary build, library "libdeflate"),
and the two quickest searches (who=bunlibz) with zlib's levels 1 and 2 there
(who=bun-zlib), which go through another driver in Bun.
"""
import sys

rows = {}
for line in open(sys.argv[1]):
    if not line.startswith("row "):
        continue
    f = dict(p.split("=", 1) for p in line.split()[1:])
    rows.setdefault((f["who"], f["set"], int(f["level"])), set()).add(int(f["out"]))

def compare(ours, theirs, levels):
    same, differ, missing = 0, [], 0
    for (who, name, level), sizes in sorted(rows.items()):
        if who != ours or level not in levels:
            continue
        other = rows.get((theirs, name, level))
        if other is None:
            missing += 1
        elif sizes == other and len(sizes) == 1:
            same += 1
        else:
            differ.append((name, level, sorted(sizes), sorted(other)))
    print(f"{ours} against {theirs}: {same} equal, {len(differ)} different, {missing} without a counterpart")
    for it in differ:
        print("  differs:", *it)
    return not differ

ok = compare("bunlib", "bun-libdeflate", {1, 2, 6, 9})
compare("bunlibz", "bun-zlib", {1, 2})
sys.exit(0 if ok else 1)
