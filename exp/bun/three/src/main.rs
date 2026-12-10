//! libdeflate and fastgzip on sets of payloads, level by level, in the rows
//! of bench.js: the best of <rounds> passes over a set, per payload.
//!
//!     three <rounds> <records.bin>...     ([u32 length][bytes] repeated)
//!
//! Each compressor is made once for a level and reused for every payload.
use std::io::Read;
use std::time::Instant;

fn records(data: &[u8]) -> Vec<&[u8]> {
    let mut recs = Vec::new();
    let mut off = 0;
    while off + 4 <= data.len() {
        let n = u32::from_le_bytes(data[off..off + 4].try_into().unwrap()) as usize;
        recs.push(&data[off + 4..off + 4 + n]);
        off += 4 + n;
    }
    recs
}

/// The best time of `rounds` passes over the payloads, in microseconds a
/// payload, and the total size of the output.
fn time(rounds: usize, recs: &[&[u8]], mut f: impl FnMut(&[u8]) -> usize) -> (f64, usize) {
    let (mut best, mut size) = (f64::MAX, 0);
    for _ in 0..rounds {
        let t = Instant::now();
        size = recs.iter().map(|r| f(r)).sum();
        best = best.min(t.elapsed().as_secs_f64());
    }
    (best / recs.len() as f64 * 1e6, size)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let rounds: usize = args[1].parse().unwrap();
    for path in &args[2..] {
        let data = std::fs::read(path).unwrap();
        let recs = records(&data);
        let name = path.rsplit('/').next().unwrap().trim_end_matches(".bin");
        let mean = recs.iter().map(|r| r.len()).sum::<usize>() / recs.len();
        let row = |who: &str, level: u32, (us, out): (f64, usize)| {
            println!("row who={who} set={name} n={} mean={mean} level={level} us={us:.3} out={out}", recs.len());
        };
        for level in 1..=9u32 {
            let mut gz = gzlocal::Gzip::new(level as i32);
            row("libdeflate", level, time(rounds, &recs, |r| gz.compress(r).len()));
        }
        for level in 0..=9u32 {
            // Every output must give its input back.
            let mut gz = fastgzip::Gzip::with_level(level as u8);
            for r in &recs {
                let mut back = Vec::with_capacity(r.len());
                flate2::read::MultiGzDecoder::new(gz.compress(r)).read_to_end(&mut back).expect("not gzip");
                assert!(back == *r, "level {level}: wrong bytes back");
            }
            let mut gz = fastgzip::Gzip::with_level(level as u8);
            row("fastgzip", level, time(rounds, &recs, |r| gz.compress(r).len()));
        }
    }
}
