#!/bin/sh
# Bootstrap AHPL: stage0 (Rust) -> ahplc1 -> ahplc2 -> ahplc3, verify fixed point.
set -e
cd "$(dirname "$0")/.."

cargo build --release
STAGE0=./target/release/ahpl
OUT=/tmp/ahpl-bootstrap
rm -rf "$OUT"
mkdir -p "$OUT"

$STAGE0 build compiler/ahplc.ahpl -o "$OUT/ahplc1"
codesign --force --sign - "$OUT/ahplc1" 2>/dev/null || true

# ahplc1 -> ahplc2 (keep unsigned copy for byte comparison: the ad-hoc
# signature embeds the file name)
"$OUT/ahplc1" compiler/ahplc.ahpl "$OUT/ahplc2"
cp "$OUT/ahplc2" "$OUT/ahplc2.unsigned"
codesign --force --sign - "$OUT/ahplc2" 2>/dev/null || true

# ahplc2 -> ahplc3
"$OUT/ahplc2" compiler/ahplc.ahpl "$OUT/ahplc3"

if cmp -s "$OUT/ahplc2.unsigned" "$OUT/ahplc3"; then
  echo "bootstrap ok: ahplc2 and ahplc3 are byte-identical"
else
  echo "bootstrap mismatch: ahplc2 != ahplc3" >&2
  exit 1
fi

codesign --force --sign - "$OUT/ahplc3" 2>/dev/null || true

# v2 cell-form examples compiled by the self-hosted compiler.
"$OUT/ahplc3" examples/fib.ahpl "$OUT/fib_v2"
codesign --force --sign - "$OUT/fib_v2" 2>/dev/null || true
"$OUT/fib_v2"

"$OUT/ahplc3" examples/hello.ahpl "$OUT/hello_v2"
codesign --force --sign - "$OUT/hello_v2" 2>/dev/null || true
"$OUT/hello_v2"

# The compiler can still compile its own (v2) source.
"$OUT/ahplc3" compiler/ahplc.ahpl "$OUT/ahplc4"
cmp -s "$OUT/ahplc2.unsigned" "$OUT/ahplc4" || { echo "self-compile mismatch" >&2; exit 1; }
