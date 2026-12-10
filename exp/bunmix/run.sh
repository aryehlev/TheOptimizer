#!/bin/sh
# Bun's DEFLATE compressor used as a library, with what fastgzip does for a
# stream of small, similar payloads added to it, next to fastgzip and
# unmodified libdeflate on this machine.
#
#   mix/         the gzip driver around Bun's encoder, and the benchmark:
#                  bunlib   Bun's compressor as it is, one kept per level,
#                           nothing allocated per call
#                  bunmix   the same with fastgzip's shared Huffman codes
#                  bunlibz, bunmixz   the two quickest searches of Bun
#   assemble.sh  makes the cargo workspace from Bun's sources (the commit of
#                the canary build that ../bun timed), Highway and mix/
#   ../bun/three libdeflate and fastgzip (its main branch) in one program
#   ../bun/bench.js   Bun.gzipSync in that canary build: Bun's compressor
#                through JavaScript, for what the library must agree with
#
# All rows are the best of ROUNDS passes over a set, per payload, on one CPU.
#
#   ROUNDS, MID_ROUNDS, BIG_ROUNDS  less work, for trying the script out
#   LOCAL=1      build with the toolchain that is installed (local/apply.sh)
#                and not the nightly that Bun pins
#   BUN_SRC, HWY, CANARY   checkouts and a build of Bun that are there already
set -e
ROUNDS=${ROUNDS:-40}
MID_ROUNDS=${MID_ROUNDS:-20}
BIG_ROUNDS=${BIG_ROUNDS:-10}
cd "$(dirname "$0")"
HERE=$(pwd)
ROOT=$(cd ../.. && pwd)
SRC=${REAL_SRC:-/tmp/realsrc}
W=/tmp/bunmixwork
rm -rf $W && mkdir -p $W $SRC $W/dump
export W ROOT SRC
BUN_COMMIT=b05d24ecfe2b2e7e80b80746d173f9dbf7e11564
HIGHWAY_COMMIT=2607d3b5b0113992fe84d3848859eae13b3b52c1
NIGHTLY=nightly-2026-11-14
echo "machine: $(uname -m), $(nproc) CPUs, $(lscpu 2>/dev/null | sed -n 's/^Model name: *//p' | head -1)"
lscpu 2>/dev/null | grep -E "L1d|L2|L3" | sed 's/^/  /'

# Bun's sources: the encoder, its interface to the kernels, the kernels, and
# its patches to Highway.
if [ -z "$BUN_SRC" ]; then
  BUN_SRC=$W/bun
  git init -q $BUN_SRC
  git -C $BUN_SRC remote add origin https://github.com/oven-sh/bun
  git -C $BUN_SRC config remote.origin.promisor true
  git -C $BUN_SRC config remote.origin.partialclonefilter blob:none
  git -C $BUN_SRC sparse-checkout set --no-cone '/src/deflate/' '/src/highway/deflate.rs' \
    '/src/jsc/bindings/highway_deflate.cpp' '/src/jsc/bindings/highway_dispatch.h' '/patches/highway/'
  git -C $BUN_SRC fetch -q --depth 1 --filter=blob:none origin $BUN_COMMIT
  git -C $BUN_SRC checkout -q FETCH_HEAD
fi
if [ -z "$HWY" ]; then
  HWY=$W/highway
  git init -q $HWY
  git -C $HWY fetch -q --depth 1 https://github.com/google/highway $HIGHWAY_COMMIT
  git -C $HWY checkout -q FETCH_HEAD
  for patch in $BUN_SRC/patches/highway/*.patch; do
    git -C $HWY apply "$patch"
  done
fi
echo "bun: $BUN_COMMIT, highway: $HIGHWAY_COMMIT"

command -v clang++ > /dev/null || sudo apt-get install -y -qq clang > /dev/null 2>&1 || true
if command -v clang++ > /dev/null; then export CXX=clang++; fi
echo "c++: $(${CXX:-c++} --version | head -1)"
sh assemble.sh $BUN_SRC $HWY $W/build
if [ -n "$LOCAL" ]; then
  sh local/apply.sh $W/build
  (cd $W/build && RUSTC_BOOTSTRAP=1 cargo build --release > $W/build.log 2>&1) || { tail -40 $W/build.log; exit 1; }
  echo "rust: $(rustc --version), with local/apply.sh"
else
  rustup toolchain install $NIGHTLY --profile minimal > /dev/null 2>&1
  (cd $W/build && cargo +$NIGHTLY build --release > $W/build.log 2>&1) || { tail -60 $W/build.log; exit 1; }
  echo "rust: $(rustc +$NIGHTLY --version)"
fi
BENCH=$W/build/target/release/bench

# The canary build of Bun that has this compressor, from the npm registry.
if [ -z "$CANARY" ]; then
  mkdir -p $W/canary
  (cd $W/canary && npm init -y > /dev/null 2>&1 && npm install --silent bun@1.4.5-canary.20261209.1 > /dev/null 2>&1)
  CANARY=$W/canary/node_modules/.bin/bun
fi
echo "canary: $($CANARY --revision)"

# libdeflate and fastgzip as it is on its main branch.
FASTGZIP=b3929a150ae9406cc15df813ac375f833275e9b8
if [ ! -d ../bun/fastgzip ]; then
  git init -q ../bun/fastgzip
  git -C ../bun/fastgzip fetch -q --depth 1 https://github.com/aryehlev/fastgzip $FASTGZIP
  git -C ../bun/fastgzip checkout -q FETCH_HEAD
fi
echo "fastgzip: $(git -C ../bun/fastgzip rev-parse HEAD)"
(cd ../bun/three && cargo build --release > /dev/null 2>&1)
THREE=$ROOT/exp/bun/three/target/release/three

sh sets.sh

CPU=$(( $(nproc) - 1 ))
S="$W/rtb_cut500.bin $W/mixed_exchange.bin $W/capture.bin $W/rtb_single.bin $W/rtb_5k.bin"
M="$W/mid/json_9k.bin $W/rtb_x3.bin $W/mid/json_16k.bin $W/rtb_x6.bin $W/mid/json_30k.bin $W/mid/text_9k.bin $W/mid/text_12k.bin $W/mid/text_24k.bin $W/mid/code_9k.bin $W/mid/code_12k.bin $W/mid/code_24k.bin"
B="$W/big/req_x12.bin $W/big/req_x24.bin $W/big/req_x100.bin $W/big/text_200k.bin $W/big/code_200k.bin $W/big/mixed_210k.bin"

for pass in 1 2; do
  echo
  echo "== run $pass: libdeflate and fastgzip"
  taskset -c $CPU $THREE $ROUNDS $S
  taskset -c $CPU $THREE $MID_ROUNDS $M
  taskset -c $CPU $THREE $BIG_ROUNDS $B
  echo
  echo "== run $pass: Bun's compressor as a library"
  if [ $pass = 1 ]; then export DUMP=$W/dump; else unset DUMP; fi
  taskset -c $CPU $BENCH $ROUNDS $S
  # Shared codes are for payloads that Bun parses at once, up to 6656 bytes.
  WHO=bunlib,bunlibz taskset -c $CPU $BENCH $MID_ROUNDS $M
  WHO=bunlib,bunlibz taskset -c $CPU $BENCH $BIG_ROUNDS $B
  unset DUMP
  echo
  echo "== run $pass: Bun, the canary build"
  LEVELS=1,2,6,9 taskset -c $CPU $CANARY ../bun/bench.js $ROUNDS $S
  TINY=0 LEVELS=1,2,6,9 taskset -c $CPU $CANARY ../bun/bench.js $MID_ROUNDS $M
  TINY=0 LEVELS=1,2,6,9 taskset -c $CPU $CANARY ../bun/bench.js $BIG_ROUNDS $B
done

# What the library wrote, read by another decoder.
echo
for f in $S $M $B; do
  name=$(basename $f .bin)
  python3 -I ../bun/readback.py $f $W/dump/$name.*.dump | sed "s/^/$name: /"
done
rm -rf $W/dump
