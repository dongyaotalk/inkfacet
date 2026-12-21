#!/usr/bin/env bash
# Run from any directory. The smoke test always uses a fresh output path.
set -euo pipefail
cd "$(dirname "$0")/.."
python3 -m unittest discover -s scripts/tests
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --workspace --release --locked
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
cli=(cargo run --quiet --locked --release -p inkfacet-cli --)
"${cli[@]}" --help
"${cli[@]}" --version
"${cli[@]}" demo "$scratch/page.png"
test -s "$scratch/page.png"
if "${cli[@]}" demo "$scratch/over.png" --scale 100 2>"$scratch/error"; then
  echo 'Expected the pixel budget to reject this request' >&2
  exit 1
fi
grep -q 'pixels, limit' "$scratch/error"
test ! -e "$scratch/over.png"
"${cli[@]}" render examples/chord.typ "$scratch/chord.png"
test -s "$scratch/chord.png"
if "${cli[@]}" render examples/chord.typ "$scratch/missing.png" --page 2 2>"$scratch/error"; then
  echo 'Expected an out-of-range physical page to fail' >&2
  exit 1
fi
grep -q 'physical page 2 outside 1..=1' "$scratch/error"
test ! -e "$scratch/missing.png"
python3 scripts/check-project.py
