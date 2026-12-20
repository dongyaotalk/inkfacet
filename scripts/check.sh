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
demo=(cargo run --quiet --locked --release -p inkfacet-cli --)
"${demo[@]}" --help
"${demo[@]}" --version
"${demo[@]}" demo "$scratch/page.png"
test -s "$scratch/page.png"
if "${demo[@]}" demo "$scratch/over.png" --scale 100 2>"$scratch/error"; then
  echo 'Expected the pixel budget to reject this request' >&2
  exit 1
fi
grep -q 'pixels, limit' "$scratch/error"
test ! -e "$scratch/over.png"
python3 scripts/check-project.py
