#!/usr/bin/env bash
# Write one TSV header and five independent samples per route to stdout.
set -euo pipefail
cd "$(dirname "$0")"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/../../target/reference}"
export RAYON_NUM_THREADS=1
cargo build --locked --release
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
bin="$CARGO_TARGET_DIR/release/inkfacet-reference"
printf 'run\troute\tpeak_rss_bytes\tcompile_ns\tsetup_ns\tdrop_ns\tfirst_ns\tpng_ns\ttotal_ns\tfixed_ns\tzoom_ns\n'
for run in 1 2 3 4 5; do
    for route in full window owned prepared view large pan; do
        case "$(uname)" in
            Darwin)
                /usr/bin/time -l "$bin" --measure "$route" >"$tmp/data" 2>"$tmp/time"
                rss=$(awk '/maximum resident set size/{print $1}' "$tmp/time")
                ;;
            Linux)
                /usr/bin/time -f '%M' -o "$tmp/time" "$bin" --measure "$route" >"$tmp/data"
                rss=$(($(cat "$tmp/time") * 1024))
                ;;
            *) echo "Use macOS or Linux with /usr/bin/time" >&2; exit 1 ;;
        esac
        test "$rss" -gt 0
        printf '%s\t%s\t%s\t%s\n' "$run" "$route" "$rss" "$(cat "$tmp/data")"
    done
done
