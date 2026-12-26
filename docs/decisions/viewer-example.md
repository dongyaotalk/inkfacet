# Viewer example · Owning a bounded page loop

**Status** · Accepted for the isolated [headless example](../../examples/viewer/README.md)

## Problem and constraints

[Reader sessions](0014-reader-session.md) reject stale or foreign tickets and frames within the renderer. The receiver has another decision after commit. A frame committed for page 1 can arrive after a new session has started on page 2. Both may have generation 1. A barrier after commit reproduced acceptance of the wrong page with a generation-only comparison. Two separate workers sharing the same open project can also start with an identical request sequence.

A sample client should make these boundaries visible without changing rendering, spawning a thread per frame, pulling in a window toolkit or publishing a new API. Only public Rust entry points and trusted local fixtures are used.

## Alternatives and evidence

A direct call requires little coordination and suits a synchronous export. It occupies the caller through compilation and drawing. A worker with a FIFO would keep stale requests alive behind a slow compilation. We use a single worker with replaceable pending and completed slots. Request replacement can cancel an active render while compilation, import and preparation are interruptible only at the host's boundaries.

Local observation on 2026-12-27, macOS 15.8.5 x86_64, Intel i7-8700B, Rust 1.100.1, unoptimized test profile. The example used the public API at base `2404264`. From the repository root run the following commands after building the example.

```sh
export CARGO_TARGET_DIR="$PWD/target/viewer"
V=examples/viewer/Cargo.toml
cargo test --manifest-path "$V" --locked compare_direct_and_queued -- --nocapture --test-threads=1
cargo test --manifest-path "$V" --locked -- --nocapture
cargo run --manifest-path "$V" --locked -- --headless
/usr/bin/time -l "$CARGO_TARGET_DIR/debug/inkfacet-viewer" --headless
```

Both paths used chapter page 4, 2 px/pt, device origin (200, 200), a 256 × 256 target and 2 MiB view capacity. Each took a first sample, ten warm-ups and 100 sequential timed draws. The test compares premultiplied bytes outside each timed interval. The queued interval spans submission through consumer receipt. The median averages the middle pair and P95 is the 95th sorted value.

| Path | Warm median | Warm P95 |
|---|---:|---:|
| Direct session | 334.342 µs | 353.936 µs |
| Worker round trip | 316.191 µs | 349.635 µs |

Direct compilation and preparation took 173.414 ms and its first draw took 64.861 ms. The worker's first reply including compilation took 103.164 ms after the direct case in the same process. Shared warm state, scheduling and test order prevent a cold-start or speed ranking. The worker reported 111 deliveries, peak output 262,144 bytes and peak retained tiles 1,364,224 bytes. A separate process running the default chapter from page 1 reported 338.669 ms to first receipt, 10 deliveries, peak output 1,048,576 bytes and maximum RSS 26,812,416 bytes. No window upload or presentation was measured.

- Across the five chapter pages and the chord diagram at 1.25 and 2 px/pt, four off-grid windows per page and scale matched 27,018,760 bytes of full-page output with zero differences. These are internal consistency checks. Independent Typst fixtures remain separate.
- Pausing the first request just before or just after ticket registration and submitting six replacements yielded five pending replacements, one cancellation, one discarded reply and one delivery in each case. Peak active, pending and completed counts were one each. No obsolete result reached the consumer.
- Tests also cover a committed late frame on page change and reopening, a stale error, a full reply slot at close, two hosts with the same project and the same first request, foreign renderer tickets, alpha conversion, invalid pages and one pixel below the required budget.

## Decision and consequences

Keep the example in its own unpublished workspace. Its dependencies point inward to the production crates. Changes to path dependencies can require rechecking the example lockfile. The [workflow](../../.github/workflows/viewer.yml) applies the root dependency policy independently.

The worker scopes a session inside its prepared page and the page inside its document. The caller owns the input and layout revision counters. A fresh open gets a distinct identity even for the same path. The mailbox checks a complete key at registration, publication and receipt. It holds no lock across rendering. The ready slot contains an owned image or an error. Receiver-held buffers have independent lifetimes.

Reconsider the approach if an application needs multiple simultaneous visible pages, if worker shutdown must preempt compilation, or if measured interaction costs exceed its budget. Such changes need evidence for the new memory and cancellation contract. The direct call remains available. Removing the example, its workflow and related documentation leaves both production and reference builds unchanged.
