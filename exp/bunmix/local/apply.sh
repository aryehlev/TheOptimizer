#!/bin/sh
# Makes a build tree compile with the toolchain that is installed here
# (stable, with RUSTC_BOOTSTRAP=1) and not the nightly that Bun pins.
set -e
B=$1
cp "$(dirname "$0")/compat.rs" $B/crates/bun_highway/compat.rs
sed -i 's/allocator_ext/allocator_api/' $B/crates/bun_highway/lib.rs $B/crates/bun_deflate/lib.rs
grep -q "mod compat" $B/crates/bun_highway/lib.rs || sed -i 's/^pub use std::io::{BorrowedBuf, BorrowedCursor};$/pub mod compat;\npub use compat::{BorrowedBuf, BorrowedCursor};/' $B/crates/bun_highway/lib.rs
sed -i 's/^use std::io::BorrowedCursor;$/use crate::BorrowedCursor;/' $B/crates/bun_highway/deflate.rs
sed -i 's/^use std::io::BorrowedCursor;$/use bun_highway::BorrowedCursor;/' $B/crates/bun_deflate/encoder/block.rs
