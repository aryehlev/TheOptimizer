//! Bun's DEFLATE compressor as a library, with codes of each payload's own
//! and with fastgzip's shared codes, on sets of payloads: what a payload
//! takes and what comes out, in the rows of ../three and bench.js.
//!
//!   bench <rounds> <records.bin>...      ([u32 length][bytes] repeated)
//!
//!   DUMP=<dir>   also write what the compressors wrote in their last
//!                checked pass, for another decoder to read back
//!   WHO=a,b      only these of the four below
//!
//! who=bunlib   levels 1 to 9 as `Bun.gzipSync(data, { level, library:
//!              "libdeflate" })` has them, one compressor kept per level
//! who=bunmix   the same searches with shared codes
//! who=bunlibz  the two quickest searches, which Bun has at zlib's levels
//!              1 and 2: level=1 hashes few positions, level=2 half of them
//! who=bunmixz  those two with shared codes
//!
//! Every output of the checked passes is inflated and compared with its
//! payload: one pass with codes of the payloads' own, which depend on
//! nothing else, and with shared codes enough passes for them to be made
//! anew twice.  A row is the best of <rounds> timed passes, per payload.
use std::io::Read;
use std::time::Instant;

use bunmix::{Codes, Gzip, SearchEffort};

fn records(path: &str) -> Vec<Vec<u8>> {
    let data = std::fs::read(path).expect("the set");
    let (mut recs, mut off) = (Vec::new(), 0);
    while off + 4 <= data.len() {
        let n = u32::from_le_bytes(data[off..off + 4].try_into().unwrap()) as usize;
        recs.push(data[off + 4..off + 4 + n].to_vec());
        off += 4 + n;
    }
    recs
}

fn inflate(gz: &[u8], back: &mut Vec<u8>) {
    back.clear();
    flate2::read::GzDecoder::new(gz).read_to_end(back).expect("a gzip stream");
}

fn make(who: &str, level: u8) -> Gzip {
    let codes = if who.starts_with("bunmix") { Codes::Shared } else { Codes::Own };
    match (who.ends_with('z'), level) {
        (false, level) => Gzip::with_level(level, codes),
        (true, 1) => Gzip::with_search(SearchEffort::Lowest, 4, codes),
        (true, _) => Gzip::with_search(SearchEffort::Lower, 4, codes),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let rounds: usize = args[1].parse().expect("rounds");
    let dump = std::env::var("DUMP").ok();
    let only = std::env::var("WHO").ok();
    for path in &args[2..] {
        let recs = records(path);
        let name = path.rsplit('/').next().unwrap().trim_end_matches(".bin");
        let bytes: usize = recs.iter().map(Vec::len).sum();
        let mean = bytes / recs.len();
        for who in ["bunlib", "bunmix", "bunlibz", "bunmixz"] {
            if only.as_deref().is_some_and(|it| !it.split(',').any(|w| w == who)) {
                continue;
            }
            let levels: &[u8] = if who.ends_with('z') { &[1, 2] } else { &[1, 2, 3, 4, 5, 6, 7, 8, 9] };
            for &level in levels {
                // Checked passes, with a compressor of their own.
                let mut gz = make(who, level);
                let passes = if who.starts_with("bunmix") { (2200 / recs.len() + 1).max(2) } else { 1 };
                let mut back = Vec::new();
                let mut kept = Vec::new();
                for pass in 0..passes {
                    for rec in &recs {
                        let out = gz.compress(rec);
                        inflate(out, &mut back);
                        assert!(back == *rec, "{name} {who} level {level}: wrong bytes back");
                        if pass + 1 == passes && dump.is_some() {
                            kept.extend_from_slice(&(out.len() as u32).to_le_bytes());
                            kept.extend_from_slice(out);
                        }
                    }
                }
                if let (Some(dir), false) = (&dump, kept.is_empty()) {
                    std::fs::write(format!("{dir}/{name}.{who}.{level}.dump"), &kept).expect("the dump");
                }
                // Timed passes, with another.
                let mut gz = make(who, level);
                for rec in &recs {
                    std::hint::black_box(gz.compress(rec).len());
                }
                let (mut best, mut size) = (f64::INFINITY, 0usize);
                let (mut least, mut most) = (usize::MAX, 0usize);
                for _ in 0..rounds {
                    let mut total = 0usize;
                    let start = Instant::now();
                    for rec in &recs {
                        total += gz.compress(std::hint::black_box(rec)).len();
                    }
                    let took = start.elapsed().as_secs_f64();
                    best = best.min(took);
                    size = total;
                    (least, most) = (least.min(total), most.max(total));
                }
                let us = best / recs.len() as f64 * 1e6;
                println!(
                    "row who={who} set={name} n={} mean={mean} level={level} us={us:.3} out={size}",
                    recs.len()
                );
                if who.starts_with("bunmix") {
                    let stats = gz.stats();
                    println!(
                        "codes who={who} set={name} level={level} payloads={} shared={} shared_counted={} own={} made={} header={} out_least={least} out_most={most}",
                        stats.payloads, stats.shared, stats.shared_counted, stats.own, stats.codes_made, gz.shared_header_len()
                    );
                }
            }
        }
    }
}
