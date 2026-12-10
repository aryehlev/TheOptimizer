// Bun.gzipSync on sets of payloads, level by level: what a payload takes and
// what comes out.
//
//   bun bench.js <rounds> <records.bin>...     ([u32 length][bytes] repeated)
//
//   LIBRARIES=libdeflate,zlib   the `library` option of Bun.gzipSync
//   LEVELS=1,2,...,9
//   DUMP=<dir>, DUMP_LEVELS=1,6,9   also write those outputs, for another
//                               decoder to read back (readback.py)
//
// A row is the best of <rounds> passes over a set, per payload, as in the
// Rust program next to this one (three/), so that the rows of both can be
// read together.  A pass is one call per payload, with the result kept just
// long enough to take its length.
import { readFileSync, writeFileSync } from "node:fs";

const [roundsArg, ...files] = process.argv.slice(2);
const rounds = Number(roundsArg);
const numbers = (name, fallback) => (process.env[name] ?? fallback).split(",").filter(Boolean).map(Number);
const levels = numbers("LEVELS", "1,2,3,4,5,6,7,8,9");
const libraries = (process.env.LIBRARIES ?? "libdeflate,zlib").split(",").filter(Boolean);
const dumpDir = process.env.DUMP;
const dumpLevels = numbers("DUMP_LEVELS", "1,6,9");

function records(path) {
  const data = readFileSync(path);
  const recs = [];
  for (let off = 0; off + 4 <= data.length; ) {
    const n = data.readUInt32LE(off);
    // A copy: each payload in memory of its own.
    recs.push(new Uint8Array(data.subarray(off + 4, off + 4 + n)));
    off += 4 + n;
  }
  return recs;
}

function same(a, b) {
  return a.length === b.length && Buffer.compare(a, b) === 0;
}

function time(recs, options) {
  let best = Infinity;
  let size = 0;
  for (let round = 0; round < rounds; round++) {
    let total = 0;
    const start = Bun.nanoseconds();
    for (let i = 0; i < recs.length; i++) total += Bun.gzipSync(recs[i], options).length;
    const took = Bun.nanoseconds() - start;
    if (took < best) best = took;
    size = total;
  }
  return [best / recs.length / 1000, size];
}

function run(name, recs) {
  const bytes = recs.reduce((sum, r) => sum + r.length, 0);
  const mean = Math.floor(bytes / recs.length);
  for (const library of libraries) {
    for (const level of levels) {
      const options = { level, library };
      // Every output must give its input back.
      const outs = recs.map(r => Bun.gzipSync(r, options));
      for (let i = 0; i < recs.length; i++) {
        if (!same(Bun.gunzipSync(outs[i]), recs[i])) throw new Error(`${name} ${library} level ${level}: wrong bytes back`);
      }
      if (dumpDir && dumpLevels.includes(level)) {
        const parts = [];
        for (const out of outs) {
          const len = Buffer.alloc(4);
          len.writeUInt32LE(out.length);
          parts.push(len, out);
        }
        writeFileSync(`${dumpDir}/${name}.${library}.${level}.dump`, Buffer.concat(parts));
      }
      Bun.gc(true);
      const [us, size] = time(recs, options);
      console.log(`row who=bun-${library} set=${name} n=${recs.length} mean=${mean} level=${level} us=${us.toFixed(3)} out=${size}`);
    }
  }
}

console.log(`bun ${Bun.version} ${Bun.revision.slice(0, 9)} ${process.arch}; libdeflate in it: ${process.versions.libdeflate ?? "none"}; zlib: ${process.versions.zlib}`);

// What a call costs when there is next to nothing to compress: 16 bytes,
// which every level stores as they are.
if (process.env.TINY !== "0") {
  let seed = 12345;
  const tiny = Array.from({ length: 2000 }, () =>
    Uint8Array.from({ length: 16 }, () => ((seed = (seed * 1103515245 + 12345) >>> 0) >>> 16) & 255),
  );
  run("tiny16", tiny);
}
for (const path of files) run(path.split("/").pop().replace(/\.bin$/, ""), records(path));
