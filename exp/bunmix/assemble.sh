#!/bin/sh
# assemble.sh <bun> <highway> <build>
#
# Makes a cargo workspace in <build> from a checkout of Bun, a checkout of
# Highway (with Bun's patches applied) and what is next to this script:
#
#   crates/bun_deflate   Bun's src/deflate: lib.rs, error.rs, format.rs and
#                        encoder/.  Two changes: lib.rs loses the modules
#                        that the encoder does not use (gzip, lanes), and
#                        encoder/block.rs gains the accessor `Block::tokens`.
#   crates/bun_highway   Bun's src/highway/deflate.rs, unchanged, under a
#                        lib.rs of ours that has nothing else
#   crates/bun_alloc     the one type that the encoder takes from bun_alloc
#   cxx/                 Bun's highway_deflate.cpp and highway_dispatch.h,
#                        unchanged
#   mix/                 ours: the gzip driver and the benchmark
set -e
HERE=$(cd "$(dirname "$0")" && pwd)
BUN=$1
HWY=$2
B=$3
rm -rf "$B/crates" "$B/cxx" "$B/mix" "$B/highway" "$B/Cargo.toml"
mkdir -p "$B/crates/bun_deflate" "$B/cxx"
cp -r "$HERE/shims/bun_alloc" "$HERE/shims/bun_highway" "$B/crates/"
cp "$BUN/src/highway/deflate.rs" "$B/crates/bun_highway/deflate.rs"
cp "$BUN/src/deflate/Cargo.toml" "$BUN/src/deflate/lib.rs" "$BUN/src/deflate/error.rs" "$BUN/src/deflate/format.rs" "$B/crates/bun_deflate/"
cp -r "$BUN/src/deflate/encoder" "$B/crates/bun_deflate/encoder"
cp "$BUN/src/jsc/bindings/highway_deflate.cpp" "$BUN/src/jsc/bindings/highway_dispatch.h" "$B/cxx/"
cp -r "$HERE/mix" "$B/mix"
cp "$HERE/workspace.toml" "$B/Cargo.toml"
ln -s "$(cd "$HWY" && pwd)" "$B/highway"
python3 - "$B" <<'PY'
import sys
b = sys.argv[1]

p = b + "/crates/bun_deflate/lib.rs"
s = open(p).read()
for old in ["pub mod gzip;\n", "pub mod lanes;\n", "    lanes::free_spare();\n"]:
    assert s.count(old) == 1, old
    s = s.replace(old, "")
open(p, "w").write(s)

p = b + "/crates/bun_deflate/encoder/block.rs"
s = open(p).read()
old = "    pub fn clear(&mut self) {\n"
new = """    /// Those of the block that is written next.
    pub fn tokens(&self) -> &[Token] {
        self.tokens.get(..self.len).unwrap_or_default()
    }

""" + old
assert s.count(old) == 1
s = s.replace(old, new)
open(p, "w").write(s)
PY
