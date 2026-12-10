#!/bin/sh
# fastgzip next to the DEFLATE compressor that Bun now has in place of
# libdeflate, and both next to unmodified libdeflate, on this machine.
#
#   three/      libdeflate and fastgzip (its main branch) in one Rust program,
#               each compressor made once for a level and reused
#   bench.js    Bun.gzipSync, run by two builds of Bun: the canary build, which
#               has the new compressor, and 1.4.4, in which `library:
#               "libdeflate"` is still libdeflate 1.26 itself, for what the
#               way through JavaScript adds
#   readback.py what the canary build wrote, read back by zlib
#   kp/         klauspost/compress gzip and Go's own, each writer made once
#               for a level and reset for every payload
#
# All rows are the best of ROUNDS passes over a set, per payload, on one CPU.
#
#   ROUNDS, MID_ROUNDS, BIG_ROUNDS  less work, for trying the script out
#   CANARY, STABLE                  the two builds of Bun, if they are there already
#   BEFORE=1                        instead of all that: the canary build of
#                                   2 December, the last one from before the
#                                   new compressor, in which both libraries are
#                                   ports of the C libraries to Rust, next to
#                                   libdeflate, fastgzip and the canary build
#   BEFOREBUN                       that build, if it is there already
set -e
ROUNDS=${ROUNDS:-40}
MID_ROUNDS=${MID_ROUNDS:-20}
BIG_ROUNDS=${BIG_ROUNDS:-10}
cd "$(dirname "$0")"
HERE=$(pwd)
ROOT=$(cd ../.. && pwd)
SRC=${REAL_SRC:-/tmp/realsrc}
W=/tmp/bunwork
rm -rf $W && mkdir -p $W $SRC $W/dump
echo "machine: $(uname -m), $(nproc) CPUs, $(lscpu 2>/dev/null | sed -n 's/^Model name: *//p' | head -1)"
lscpu 2>/dev/null | grep -E "L1d|L2|L3" | sed 's/^/  /'
echo "$(rustc --version)"

# The two builds of Bun, from the npm registry.
if [ -z "$CANARY" ]; then
  mkdir -p $W/canary $W/stable
  (cd $W/canary && npm init -y > /dev/null 2>&1 && npm install --silent bun@1.4.5-canary.20261209.1 > /dev/null 2>&1)
  (cd $W/stable && npm init -y > /dev/null 2>&1 && npm install --silent bun@1.4.4 > /dev/null 2>&1)
  CANARY=$W/canary/node_modules/.bin/bun
  STABLE=$W/stable/node_modules/.bin/bun
fi
echo "canary: $($CANARY --revision)"
echo "stable: $($STABLE --revision)"
if [ -n "$BEFORE" ]; then
  if [ -z "$BEFOREBUN" ]; then
    mkdir -p $W/before
    (cd $W/before && npm init -y > /dev/null 2>&1 && npm install --silent bun@1.4.5-canary.20261202.1 > /dev/null 2>&1)
    BEFOREBUN=$W/before/node_modules/.bin/bun
  fi
  echo "before: $($BEFOREBUN --revision)"
fi

# fastgzip as it is on its main branch.
FASTGZIP=b3929a150ae9406cc15df813ac375f833275e9b8
if [ ! -d fastgzip ]; then
  git init -q fastgzip
  git -C fastgzip fetch -q --depth 1 https://github.com/aryehlev/fastgzip $FASTGZIP
  git -C fastgzip checkout -q FETCH_HEAD
fi
echo "fastgzip: $(git -C fastgzip rev-parse HEAD)"
(cd three && cargo build --release > /dev/null 2>&1)
if (cd kp && go mod tidy > /dev/null 2>&1 && go build -o kp .); then
  echo "$(cd kp && go version), klauspost/compress $(cd kp && go list -m -f '{{.Version}}' github.com/klauspost/compress)"
else
  echo "kp: not built"
fi

# Payloads: the same sets as in ../levels/run.sh.
python3 "$ROOT/gzlocal/bench/rtbgen.py" $W/rtb 400 6 > /dev/null
fetch() {
  if [ ! -d "$SRC/$1" ]; then
    git init -q "$SRC/$1"
    git -C "$SRC/$1" fetch -q --depth 1 "https://github.com/$2" "$3"
    git -C "$SRC/$1" checkout -q FETCH_HEAD
  fi
  python3 -I "$ROOT/exp/real/find_bidrequests.py" "$SRC/$1" "$W/$1.jsonl" > /dev/null
}
fetch RTB4FREE_bidder RTB4FREE/bidder 5cadf9f43fd4fadcd67900a6b41c8bc210131a1f
fetch rtbkit_rtbkit rtbkit/rtbkit 502d06acc3f8d90438946b6ae742190f2f4b4fbb
fetch Vungle_vungo Vungle/vungo bcc58646a2d9c195880779334994133c8e28175d
fetch bsm_openrtb bsm/openrtb e622479794dacd246351de4aa163a550fedd2d46
fetch mxmCherry_openrtb mxmCherry/openrtb d4f4e46b7ea89cea8471220220ea5161e6d5ecfd
fetch prebid_openrtb prebid/openrtb 0d01af1cd27503d7edd0584fadb7e740ab83cc9c
fetch openrtb_examples openrtb/examples fadea3b44e0dea41f4b66961721a65efa179c425
fetch InteractiveAdvertisingBureau_openrtb2.x InteractiveAdvertisingBureau/openrtb2.x 21109db5519c20422d413f3a45732fe9916a93e4
fetch InteractiveAdvertisingBureau_openrtb InteractiveAdvertisingBureau/openrtb f3fb64bb9e5fb0ae65bbf71feff6b7596e1e7d1a
fetch openrtb_openrtb2x openrtb/openrtb2x 57a9ee1c26d959160b1d16b220a516304ca660f6
python3 -I "$ROOT/exp/real/make_sets.py" $W > /dev/null
python3 - $W <<'PY'
import struct, sys
w = sys.argv[1]
d = open(w + "/rtb_single.bin", "rb").read()
recs, off = [], 0
while off + 4 <= len(d):
    n = struct.unpack_from("<I", d, off)[0]
    recs.append(d[off + 4:off + 4 + n])
    off += 4 + n
def arrays(name, k, cut=None):
    with open(w + "/" + name, "wb") as f:
        for i in range(0, len(recs) - k + 1, k):
            b = b"[" + b",".join(recs[i:i + k]) + b"]"
            if cut:
                b = b[:cut]
            f.write(struct.pack("<I", len(b)) + b)
arrays("rtb_5k.bin", 2, 5000)
arrays("rtb_x3.bin", 3)
arrays("rtb_x6.bin", 6)
with open(w + "/rtb_cut500.bin", "wb") as f:
    for r in recs:
        f.write(struct.pack("<I", 500) + r[-500:])
PY
mkdir -p $W/big $W/mid
{ find "$ROOT/gzlocal/vendor/stock" -name '*.[ch]' | sort | xargs cat
  find "$ROOT/exp/levels" "$ROOT/gzlocal/src" -name '*.rs' -not -path '*/target/*' | sort | xargs cat; } > $W/big/text.src
python3 -I "$ROOT/exp/levels/tools/bigsets.py" $W/rtb_single.bin $W/big $W/big/text.src "$(readlink -f "$(command -v python3)")"
python3 -I "$ROOT/exp/levels/tools/midsets.py" $W/rtb_single.bin $W/mid $W/big/text.src "$(readlink -f "$(command -v python3)")"
rm $W/big/text.src

CPU=$(( $(nproc) - 1 ))
S="$W/rtb_cut500.bin $W/mixed_exchange.bin $W/capture.bin $W/rtb_single.bin $W/rtb_5k.bin"
M="$W/mid/json_9k.bin $W/rtb_x3.bin $W/mid/json_16k.bin $W/rtb_x6.bin $W/mid/json_30k.bin $W/mid/text_9k.bin $W/mid/text_12k.bin $W/mid/text_24k.bin $W/mid/code_9k.bin $W/mid/code_12k.bin $W/mid/code_24k.bin"
B="$W/big/req_x12.bin $W/big/req_x24.bin $W/big/req_x100.bin $W/big/text_200k.bin $W/big/code_200k.bin $W/big/mixed_210k.bin"

if [ -n "$EXP" ]; then
  # Only where the time of Bun's compressor goes, next to fastgzip, on the
  # small sets and one of 16 KB.
  for pass in 1 2; do
    echo
    echo "== run $pass: libdeflate and fastgzip"
    taskset -c $CPU three/target/release/three $ROUNDS $S $W/mid/json_16k.bin
    echo
    echo "== run $pass: Bun, the canary build, with the search switched off or turned down"
    taskset -c $CPU $CANARY split.js $ROUNDS $S $W/mid/json_16k.bin
  done
  exit 0
fi

if [ -n "$BEFORE" ]; then
  # Bun's ports of libdeflate and of zlib to Rust, from before its present
  # compressor, next to libdeflate, fastgzip and that compressor.
  for pass in 1 2; do
    echo
    echo "== run $pass: libdeflate and fastgzip"
    taskset -c $CPU three/target/release/three $ROUNDS $S
    taskset -c $CPU three/target/release/three $MID_ROUNDS $M
    taskset -c $CPU three/target/release/three $BIG_ROUNDS $B
    echo
    echo "== run $pass: Bun, the build of 2 December"
    if [ $pass = 1 ]; then export DUMP=$W/dump; else unset DUMP; fi
    taskset -c $CPU $BEFOREBUN bench.js $ROUNDS $S
    TINY=0 taskset -c $CPU $BEFOREBUN bench.js $MID_ROUNDS $M
    TINY=0 taskset -c $CPU $BEFOREBUN bench.js $BIG_ROUNDS $B
    unset DUMP
    echo
    echo "== run $pass: Bun, the canary build"
    LEVELS=1,2,6,9 taskset -c $CPU $CANARY bench.js $ROUNDS $S
    TINY=0 LEVELS=1,2,6,9 taskset -c $CPU $CANARY bench.js $MID_ROUNDS $M
    TINY=0 LEVELS=1,2,6,9 taskset -c $CPU $CANARY bench.js $BIG_ROUNDS $B
  done
  # What the build of 2 December wrote, read by another decoder.
  echo
  for f in $S $M $B; do
    name=$(basename $f .bin)
    python3 -I readback.py $f $W/dump/$name.*.dump | sed "s/^/$name: /"
  done
  rm -rf $W/dump
  exit 0
fi

for pass in 1 2; do
  echo
  echo "== run $pass: libdeflate and fastgzip"
  taskset -c $CPU three/target/release/three $ROUNDS $S
  taskset -c $CPU three/target/release/three $MID_ROUNDS $M
  taskset -c $CPU three/target/release/three $BIG_ROUNDS $B
  echo
  echo "== run $pass: klauspost/compress and Go's compress/gzip"
  taskset -c $CPU kp/kp $ROUNDS $S
  taskset -c $CPU kp/kp $MID_ROUNDS $M
  taskset -c $CPU kp/kp $BIG_ROUNDS $B
  echo
  echo "== run $pass: Bun, the canary build"
  if [ $pass = 1 ]; then export DUMP=$W/dump; else unset DUMP; fi
  taskset -c $CPU $CANARY bench.js $ROUNDS $S
  TINY=0 taskset -c $CPU $CANARY bench.js $MID_ROUNDS $M
  TINY=0 taskset -c $CPU $CANARY bench.js $BIG_ROUNDS $B
  unset DUMP
done
echo
echo "== Bun 1.4.4, in which the library is libdeflate itself"
LIBRARIES=libdeflate taskset -c $CPU $STABLE bench.js $ROUNDS $S
TINY=0 LIBRARIES=libdeflate taskset -c $CPU $STABLE bench.js $MID_ROUNDS $M
TINY=0 LIBRARIES=libdeflate taskset -c $CPU $STABLE bench.js $BIG_ROUNDS $B

# What the canary build wrote, read by another decoder.
echo
for f in $S $M $B; do
  name=$(basename $f .bin)
  python3 -I readback.py $f $W/dump/$name.*.dump | sed "s/^/$name: /"
done
rm -rf $W/dump
