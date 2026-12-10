//! gzip with the DEFLATE compressor of Bun, used as a library, and with what
//! fastgzip does for a stream of small, similar payloads on top of it.
//!
//! The search and the writing are Bun's: the crates `bun_deflate` (encoder)
//! and `bun_highway` (the interface to the kernels) and the kernels in
//! highway_deflate.cpp, as they are in Bun but for one accessor
//! (`Block::tokens`).  This file takes the place of Bun's
//! `bun_zlib::one_shot`: [`Gzip::compress`] goes through the same steps as
//! `one_shot::Compressor::compress` does for a gzip stream, so with
//! [`Codes::Own`] it writes what `Bun.gzipSync(data, { level, library:
//! "libdeflate" })` writes.
//!
//! What is fastgzip's:
//!
//! - one compressor per thread that is kept, with its output buffer, so
//!   nothing is allocated per call;
//! - the checksum first;
//! - with [`Codes::Shared`], Huffman codes that were made from earlier
//!   payloads: a payload's tokens are not counted, no codes are made for it,
//!   and the block header is copied.  The codes are kept current on
//!   fastgzip's schedule, and a payload that they do not suit gets codes of
//!   its own.  The output then depends on the payloads before it.
#![feature(core_io_borrowed_buf)]

use bun_deflate::encoder::{Bits, Block, Effort, Method, Parser, Scratch, Window};
use bun_deflate::format::{DYNAMIC, STORED};
use bun_deflate::{Error, Result, copy_prefix};
use bun_highway::BorrowedBuf;
use bun_highway::deflate::{Codes as Tables, Dynamic, Frequencies, count, write};

pub use bun_deflate::encoder::Effort as SearchEffort;

/// How far past the bytes that it completes a flush writes.
const SLACK: usize = 8;
const HEADER_LEN: usize = 10;
const TRAILER_LEN: usize = 8;
const MAX_STORED_LEN: usize = 65535;
/// As in Bun's `one_shot`.
const MIN_BLOCK_LEN: usize = 5000;
const WINDOW_BITS: u8 = 15;
/// Below this the header of the shared codes is a large part of the output.
const MIN_SHARED_LEN: usize = 1024;
/// The first index of the distances in [`Frequencies`].
const DISTANCES: usize = 288;
const END_OF_BLOCK: usize = 256;

/// Writes a stream from the lowest bit of its first byte, as Bun's
/// `one_shot::bit_writer` does.
#[derive(Clone, Copy, Default)]
struct BitWriter {
    buffer: u64,
    /// At most 7 after a flush.
    count: u32,
    /// Where the lowest bits of `buffer` go.
    position: usize,
}

impl BitWriter {
    fn at(position: usize) -> Self {
        Self { position, ..Self::default() }
    }

    /// Where the bytes end once `bits` more are written.
    fn end_after(self, bits: u32) -> usize {
        self.position + (self.count + bits).div_ceil(8) as usize
    }

    #[inline(always)]
    fn add(&mut self, bits: u64, count: u32) {
        self.buffer |= bits.wrapping_shl(self.count);
        self.count += count;
    }

    /// Also writes the byte that is not complete yet.
    #[inline(always)]
    fn flush(&mut self, output: &mut [u8]) {
        let rest = output.get_mut(self.position..);
        if let Some(to) = rest.and_then(<[u8]>::first_chunk_mut) {
            *to = self.buffer.to_le_bytes();
        }
        self.buffer = self.buffer.wrapping_shr(self.count & !7);
        self.position += self.count as usize / 8;
        self.count %= 8;
    }
}

/// Where the Huffman codes of a payload come from.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Codes {
    /// From the payload itself, as in Bun.
    Own,
    /// From the payloads before it, as in fastgzip's level 0.
    Shared,
}

/// How the payloads of a compressor were written.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Stats {
    pub payloads: u64,
    /// With the shared codes, and nothing counted.
    pub shared: u64,
    /// With the shared codes, and counted for the next ones.
    pub shared_counted: u64,
    /// As Bun writes them: with codes of their own, the fixed codes, or stored.
    pub own: u64,
    pub codes_made: u64,
}

/// The codes that the payloads of a compressor share.
struct Shared {
    dynamic: Dynamic,
    tables: Tables,
    /// What a block that is the whole stream starts with, in bytes that are
    /// full, and the bits that follow them.
    header: [u8; 896],
    header_len: usize,
    after_header: Bits,
    is_made: bool,
    /// Whether the bytes from 128 on have codewords. They get them once a
    /// payload has had one: 128 codewords more make the header longer.
    covers_high: bool,
    wants_high: bool,
    /// Of the payloads that were counted, the older the less.
    sums: [u32; 320],
    seen: u64,
    next_make: u64,
    bad_fits: u8,
}

impl Shared {
    fn new() -> Box<Self> {
        Box::new(Self {
            dynamic: Dynamic::UNMADE,
            tables: Tables { first: [0; _], second: [0; _], end_of_block: 0 },
            header: [0; _],
            header_len: 0,
            after_header: Bits::default(),
            is_made: false,
            covers_high: false,
            wants_high: false,
            sums: [0; _],
            seen: 0,
            next_make: 1,
            bad_fits: 0,
        })
    }

    /// Whether the symbols of the payload that comes now go into the next codes.
    fn counts_next(&self) -> bool {
        self.seen < 14 || self.next_make - self.seen <= 32
    }

    fn add(&mut self, frequencies: &Frequencies) {
        for (sum, &added) in self.sums.iter_mut().zip(frequencies) {
            *sum += u32::from(added);
        }
        self.sums[END_OF_BLOCK] += 1;
    }

    /// From what has been counted. Every ASCII byte, every length and every
    /// distance gets a codeword, whether it has occurred or not, and so do
    /// the other bytes once one of them has.
    fn make(&mut self) {
        let most = self.sums.iter().copied().max().unwrap_or(0);
        let shift = (32 - most.leading_zeros()).saturating_sub(14);
        let mut frequencies: Frequencies = [0; _];
        for (to, &sum) in frequencies.iter_mut().zip(&self.sums) {
            *to = (sum >> shift) as u16;
        }
        self.covers_high = self.wants_high;
        let (litlen, distances) = frequencies.split_at_mut(DISTANCES);
        let (low, rest) = litlen.split_at_mut(128);
        let (high, lengths) = rest.split_at_mut(128);
        let high = if self.covers_high { high } else { &mut [] };
        for it in low.iter_mut().chain(high).chain(&mut lengths[..30]).chain(&mut distances[..30]) {
            *it = (*it).max(1);
        }
        self.dynamic.make(&frequencies);
        let mut bits = Bits { value: u64::from(DYNAMIC << 1 | 1), count: 3 };
        let header = self.dynamic.start_block(&mut self.tables, &mut bits);
        self.header_len = header.len();
        self.header[..header.len()].copy_from_slice(header);
        self.after_header = bits;
        self.is_made = true;
        self.bad_fits = 0;
        // Old payloads fade.
        self.sums.iter_mut().for_each(|it| *it /= 2);
    }

    /// After a payload has gone into the sums: new codes after the 1st, 2nd,
    /// 6th and 14th, and then every 1024 payloads, or when the codes have
    /// suited three payloads in a row badly.
    fn make_if_due(&mut self) -> bool {
        if self.seen >= self.next_make {
            self.make();
            self.next_make = match self.seen {
                ..2 => 2,
                2..6 => 6,
                6..14 => 14,
                _ => self.seen + 1024,
            };
            true
        } else if self.bad_fits >= 3 {
            self.make();
            true
        } else {
            false
        }
    }
}

/// A gzip compressor that is kept, for one thread and one kind of payload.
pub struct Gzip {
    method: Method,
    /// Up to this length nothing is looked for, as in Bun.
    stored_up_to: usize,
    extra_flags: u8,
    window: Window,
    parser: Parser,
    block: Block,
    out: Vec<u8>,
    shared: Option<Box<Shared>>,
    stats: Stats,
}

impl Gzip {
    /// With the search of `level` as `Bun.gzipSync(data, { level, library:
    /// "libdeflate" })` has it: 1 to 9.
    pub fn with_level(level: u8, codes: Codes) -> Self {
        let level = level.clamp(1, 9);
        let effort = match level {
            1 => Effort::LowerInText,
            2..=4 => Effort::Low,
            5..=6 => Effort::Medium,
            7 => Effort::High,
            _ => Effort::Highest,
        };
        let min_len = if level == 1 { 4 } else { 3 };
        let mut this = Self::with_search(effort, min_len, codes);
        this.stored_up_to = usize::from(55 - 4 * level);
        this.extra_flags = match level {
            ..2 => 4,
            2..8 => 0,
            _ => 2,
        };
        this
    }

    /// With any of the searches. `min_len` is 3 or 4: shorter matches are not looked for.
    pub fn with_search(effort: Effort, min_len: u8, codes: Codes) -> Self {
        Self {
            method: Method::Matches { effort, min_len },
            stored_up_to: 0,
            extra_flags: 0,
            window: Window::default(),
            parser: Parser::default(),
            block: Block::default(),
            out: Vec::new(),
            shared: (codes == Codes::Shared).then(Shared::new),
            stats: Stats::default(),
        }
    }

    pub fn stats(&self) -> Stats {
        self.stats
    }

    /// How many bytes the header of the shared codes takes, with the 3 bits in front of it.
    pub fn shared_header_len(&self) -> usize {
        self.shared.as_ref().map_or(0, |it| it.header_len)
    }

    /// A complete gzip stream, which is valid until the next call.
    pub fn compress(&mut self, input: &[u8]) -> &[u8] {
        // First, so that the search finds the payload in the cache.
        let crc = crc32fast::hash(input);
        // Room for the worst case: with shared codes that do not suit it at
        // all, a payload takes 15 bits a byte before it is written again.
        let blocks = input.len().div_ceil(MIN_BLOCK_LEN).max(1);
        let limit = HEADER_LEN + 2 * input.len() + 5 * blocks + 1024 + TRAILER_LEN + SLACK;
        if self.out.len() < limit {
            self.out.resize(limit, 0);
        }
        self.out[..HEADER_LEN].copy_from_slice(&[0x1F, 0x8B, 8, 0, 0, 0, 0, 0, self.extra_flags, 255]);
        self.stats.payloads += 1;
        let end = self.deflate(input).expect("the buffer has room for the worst case");
        let trailer = u64::from(crc) | (input.len() as u64 & 0xFFFF_FFFF) << 32;
        self.out[end..end + TRAILER_LEN].copy_from_slice(&trailer.to_le_bytes());
        &self.out[..end + TRAILER_LEN]
    }

    /// The steps of `bun_zlib::one_shot::Compressor::deflate`. Returns where the stream ends.
    fn deflate(&mut self, input: &[u8]) -> Result<usize> {
        let Self { method, window, parser, block, out, shared, stats, .. } = self;
        let method = *method;
        let mut writer = BitWriter::at(HEADER_LEN);
        if input.len() <= self.stored_up_to {
            write_stored(out, &mut writer, input, true)?;
            stats.own += 1;
            return Ok(writer.end_after(0));
        }
        window.size = 1 << WINDOW_BITS;
        window.clear();
        block.clear();
        parser.clear();
        let (mut unread, mut unwritten) = (input, input);
        Scratch::lend(|scratch| {
            if Scratch::has_memory_for(method, input.len()) {
                scratch.lend_memory(window, parser, block);
                copy_prefix(window.extend(input.len()), input);
                let result = match parser.parse(method, window, true, false, scratch, block) {
                    Some(()) => match shared {
                        Some(shared) if input.len() >= MIN_SHARED_LEN => {
                            write_shared(out, &mut writer, input, block, scratch, shared, stats)
                        }
                        _ => {
                            stats.own += 1;
                            write_tokens(out, &mut writer, input, block, scratch, true)
                        }
                    },
                    None => Err(Error::InsufficientSpace),
                };
                scratch.take_memory(window, parser, block);
                return result;
            }
            stats.own += 1;
            window.try_reserve(input.len())?;
            block.try_reserve(usize::MAX, input.len())?;
            parser.try_reserve(method, window)?;
            loop {
                let (wanted, read);
                if !window.has_room_for_batch() {
                    window.drop_what_is_too_far();
                }
                wanted = Parser::wanted(window);
                (read, unread) = unread.split_at(wanted.min(unread.len()));
                copy_prefix(window.extend(read.len()), read);
                let start = window.position;
                if start == window.end {
                    return write_tokens(out, &mut writer, unwritten, block, scratch, true);
                }
                if block.has_room(window.lookahead()) {
                    parser
                        .parse(method, window, unread.is_empty(), false, scratch, block)
                        .ok_or(Error::InsufficientSpace)?;
                    if !block.has_ended() {
                        continue;
                    }
                }
                let data;
                let len = (i64::from(start) - window.block_start) as usize;
                (data, unwritten) = unwritten.split_at(len.min(unwritten.len()));
                window.block_start = start.into();
                write_tokens(out, &mut writer, data, block, scratch, false)?;
            }
        })??;
        Ok(writer.end_after(0))
    }
}

fn write_stored(out: &mut [u8], writer: &mut BitWriter, mut data: &[u8], is_final: bool) -> Result<()> {
    loop {
        let (block, rest) = data.split_at(data.len().min(MAX_STORED_LEN));
        let len = block.len() as u32;
        let output = out.get_mut(..writer.end_after(3 + 32) + SLACK).ok_or(Error::InsufficientSpace)?;
        writer.add((u32::from(is_final && rest.is_empty()) | (STORED << 1)).into(), 3);
        writer.add(0, writer.count.wrapping_neg() % 8);
        writer.add((len | (!len << 16)).into(), 32);
        writer.flush(output);
        let start = writer.end_after(0);
        out.get_mut(start..start + block.len()).ok_or(Error::InsufficientSpace)?.copy_from_slice(block);
        *writer = BitWriter::at(start + block.len());
        data = rest;
        if data.is_empty() {
            return Ok(());
        }
    }
}

fn stored_cost(writer: &BitWriter, data: &[u8]) -> usize {
    (writer.count as usize + 3).wrapping_neg() % 8 + 32 + 40 * (data.len().div_ceil(MAX_STORED_LEN).max(1) - 1) + 8 * data.len()
}

/// Bun's way: `block` stands for `data`, and is written in the form that is the shortest.
fn write_tokens(
    out: &mut [u8],
    writer: &mut BitWriter,
    data: &[u8],
    block: &mut Block,
    scratch: &mut Scratch,
    is_final: bool,
) -> Result<()> {
    let plan = block.plan(false, scratch);
    if 3 + stored_cost(writer, data) <= plan.bits as usize {
        write_stored(out, writer, data, is_final)?;
    } else {
        let output = out.get_mut(..writer.end_after(plan.bits) + SLACK).ok_or(Error::InsufficientSpace)?;
        let mut room = BorrowedBuf::from(output.get_mut(writer.position..).unwrap_or_default());
        let mut bits = Bits { value: writer.buffer, count: writer.count as usize };
        let has_fitted = block.write(plan, is_final, room.unfilled(), &mut bits);
        writer.position += room.len();
        (writer.buffer, writer.count) = (bits.value, bits.count as u32);
        writer.flush(output);
        if !has_fitted {
            return Err(Error::InsufficientSpace);
        }
    }
    block.start_next();
    Ok(())
}

/// fastgzip's way, for a block that is the whole stream: with the codes that
/// are there already, unless they do not suit it.
fn write_shared(
    out: &mut [u8],
    writer: &mut BitWriter,
    data: &[u8],
    block: &mut Block,
    scratch: &mut Scratch,
    shared: &mut Shared,
    stats: &mut Stats,
) -> Result<()> {
    let start = *writer;
    let is_counted = shared.counts_next();
    shared.seen += 1;
    let mut shared_end = None;
    // The tokens have no other literals than the bytes of the payload.
    let has_high = data.iter().fold(0, |all, byte| all | byte) >= 128;
    shared.wants_high |= has_high;
    if shared.is_made && (shared.covers_high || !has_high) {
        let tokens = block.tokens();
        let at = start.position;
        out.get_mut(at..at + shared.header_len)
            .ok_or(Error::InsufficientSpace)?
            .copy_from_slice(&shared.header[..shared.header_len]);
        let mut bits = shared.after_header;
        let mut room = BorrowedBuf::from(out.get_mut(at + shared.header_len..).unwrap_or_default());
        if write(tokens, &shared.tables, room.unfilled(), &mut bits) {
            *writer = BitWriter {
                buffer: bits.value,
                count: bits.count as u32,
                position: at + shared.header_len + room.len(),
            };
            writer.flush(out);
            // Stored, it would take 5 bytes more than it is long.
            if writer.end_after(0) - at <= data.len() + 5 {
                shared_end = Some(writer.end_after(0));
            }
        }
    }
    if !is_counted {
        if shared_end.is_some() {
            stats.shared += 1;
            block.start_next();
            return Ok(());
        }
        // They do not suit it at all: it takes more than its own length.
        shared.bad_fits += 1;
    }
    // Counted for the next codes, and compared with codes of its own.
    let mut frequencies: Frequencies = [0; _];
    count(block.tokens(), &mut frequencies);
    shared.add(&frequencies);
    // The plan counts the 3 bits that a block starts with.
    let own_bits = (block.plan(false, scratch).bits as usize).min(3 + stored_cost(&start, data));
    let own_bytes = own_bits.div_ceil(8);
    let is_bad = shared_end.is_none_or(|end| 100 * (end - start.position) > 103 * own_bytes);
    if is_counted {
        shared.bad_fits = if is_bad && shared.is_made { shared.bad_fits + 1 } else { 0 };
    }
    if shared_end.is_some_and(|end| end - start.position <= own_bytes) {
        stats.shared_counted += 1;
        block.start_next();
    } else {
        *writer = start;
        stats.own += 1;
        write_tokens(out, writer, data, block, scratch, true)?;
    }
    if shared.make_if_due() {
        stats.codes_made += 1;
    }
    Ok(())
}
