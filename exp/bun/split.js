// Where the time of Bun's compressor goes: Bun.gzipSync with the search
// switched off or turned down, in the rows of bench.js.
//
//   bun split.js <rounds> <records.bin>...
//
// "huffman" is the zlib strategy that looks for no matches at all: what is
// left is counting the bytes, making codes for them and writing them.
import { readFileSync } from "node:fs";

const [roundsArg, ...files] = process.argv.slice(2);
const rounds = Number(roundsArg);
const cases = {
  "zlib6": { level: 6 },
  "zlib6-huffman": { level: 6, strategy: 2 },
  "zlib6-rle": { level: 6, strategy: 3 },
  "zlib1": { level: 1 },
  "zlib1-huffman": { level: 1, strategy: 2 },
  "ld1": { level: 1, library: "libdeflate" },
  "ld2": { level: 2, library: "libdeflate" },
};
console.log(`bun ${Bun.version} ${Bun.revision.slice(0, 9)} ${process.arch}`);
for (const path of files) {
  const data = readFileSync(path);
  const recs = [];
  for (let off = 0; off + 4 <= data.length; ) {
    const n = data.readUInt32LE(off);
    recs.push(new Uint8Array(data.subarray(off + 4, off + 4 + n)));
    off += 4 + n;
  }
  const name = path.split("/").pop().replace(/\.bin$/, "");
  const mean = Math.floor(recs.reduce((sum, r) => sum + r.length, 0) / recs.length);
  for (const [which, options] of Object.entries(cases)) {
    for (const r of recs) {
      if (Buffer.compare(Bun.gunzipSync(Bun.gzipSync(r, options)), r) !== 0) throw new Error(`${name} ${which}: wrong bytes back`);
    }
    Bun.gc(true);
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
    console.log(`row who=bun-${which} set=${name} n=${recs.length} mean=${mean} level=${options.level} us=${(best / recs.length / 1000).toFixed(3)} out=${size}`);
  }
}
