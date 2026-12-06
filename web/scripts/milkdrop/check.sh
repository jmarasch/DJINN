#!/bin/sh
# Converts every preset the way the MilkDrop frame does (bracketed first, see
# src/milkdrop/bracket.ts) and flags anything the converter still turned into
# a logic "and", its mistake with unbracketed operations.
# Usage, from web/: sh scripts/milkdrop/check.sh . src/milkdrop/presets/*.milk
W=$1; shift
for f in "$@"; do
  out=$(node "$(dirname "$0")/convert.mjs" "$W" "$f")
  case "$out" in *failed:*) echo "FAILED $f: $out" | head -3; continue;; esac
  bad=$(printf '%s\n' "$out" | grep -v 'bvecTernary\|m_scalar\|matrix_row' | grep -c '&&')
  echo "$(basename "$f"): $bad suspicious"
done
