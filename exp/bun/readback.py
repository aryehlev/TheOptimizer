#!/usr/bin/env python3
"""readback.py <records.bin> <dump>...: do the dumps hold the records?

A dump is what bench.js wrote for one set, library and level: [u32 length]
[gzip stream] for each record, in order.  Each stream is read by zlib and
must give the record back.
"""
import struct, sys, zlib

def chunks(path):
    d = open(path, "rb").read()
    out, off = [], 0
    while off + 4 <= len(d):
        n = struct.unpack_from("<I", d, off)[0]
        out.append(d[off + 4:off + 4 + n])
        off += 4 + n
    assert off == len(d), path
    return out

recs = chunks(sys.argv[1])
for dump in sys.argv[2:]:
    outs = chunks(dump)
    assert len(outs) == len(recs), (dump, len(outs), len(recs))
    for rec, out in zip(recs, outs):
        assert zlib.decompress(out, 31) == rec, dump
print(f"{len(sys.argv) - 2} dumps of {len(recs)} payloads read back by zlib {zlib.ZLIB_RUNTIME_VERSION}")
