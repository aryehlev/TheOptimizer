// klauspost/compress gzip (and Go's own compress/gzip) on sets of payloads,
// level by level, in the rows of bench.js and three/: the best of <rounds>
// passes over a set, per payload.
//
//	kp <rounds> <records.bin>...     ([u32 length][bytes] repeated)
//
// A writer is made once for a level and reset for every payload, into a
// buffer that is reused: what a server does that keeps its writers in a pool.
package main

import (
	"bytes"
	stdgzip "compress/gzip"
	"encoding/binary"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"time"

	kpgzip "github.com/klauspost/compress/gzip"
)

type writer interface {
	io.WriteCloser
	Reset(io.Writer)
}

func records(path string) [][]byte {
	data, err := os.ReadFile(path)
	if err != nil {
		panic(err)
	}
	var recs [][]byte
	for off := 0; off+4 <= len(data); {
		n := int(binary.LittleEndian.Uint32(data[off:]))
		recs = append(recs, data[off+4:off+4+n])
		off += 4 + n
	}
	return recs
}

func main() {
	rounds, _ := strconv.Atoi(os.Args[1])
	var buf bytes.Buffer
	for _, path := range os.Args[2:] {
		recs := records(path)
		name := strings.TrimSuffix(filepath.Base(path), ".bin")
		total := 0
		for _, r := range recs {
			total += len(r)
		}
		for _, who := range []string{"klauspost", "go-std"} {
			for level := 1; level <= 9; level++ {
				var w writer
				if who == "klauspost" {
					w, _ = kpgzip.NewWriterLevel(&buf, level)
				} else {
					w, _ = stdgzip.NewWriterLevel(&buf, level)
				}
				one := func(r []byte) int {
					buf.Reset()
					w.Reset(&buf)
					w.Write(r)
					w.Close()
					return buf.Len()
				}
				// Every output must give its input back (read by Go's own reader).
				for _, r := range recs {
					one(r)
					zr, err := stdgzip.NewReader(bytes.NewReader(buf.Bytes()))
					if err != nil {
						panic(err)
					}
					back, err := io.ReadAll(zr)
					if err != nil || !bytes.Equal(back, r) {
						panic(fmt.Sprintf("%s level %d: wrong bytes back", who, level))
					}
				}
				best, size := time.Duration(1<<62), 0
				for round := 0; round < rounds; round++ {
					sum := 0
					start := time.Now()
					for _, r := range recs {
						sum += one(r)
					}
					if took := time.Since(start); took < best {
						best = took
					}
					size = sum
				}
				fmt.Printf("row who=%s set=%s n=%d mean=%d level=%d us=%.3f out=%d\n",
					who, name, len(recs), total/len(recs), level, float64(best.Nanoseconds())/float64(len(recs))/1000, size)
			}
		}
	}
}
