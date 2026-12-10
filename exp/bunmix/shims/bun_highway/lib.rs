//! Of Bun's `bun_highway`, the interface to the kernels of the DEFLATE
//! compressor (deflate.rs, as it is in Bun).
#![feature(allocator_ext, core_io_borrowed_buf, fn_align, hint_prefetch)]

pub mod deflate;

pub use std::io::{BorrowedBuf, BorrowedCursor};
