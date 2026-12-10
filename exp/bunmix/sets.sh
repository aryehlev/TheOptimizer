#!/bin/sh
# sets.sh: the payload sets of ../bun/run.sh and ../levels/run.sh, into $W.
# Wants W (where they go), ROOT (this repository) and SRC (where the public
# repositories that some of them are made from are kept).
set -e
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
