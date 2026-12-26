# Headless viewer example

Run a reader's page loop from the terminal. This example uses the public import, scene and CPU crates. It opens no windows and writes no document files. The [five-page chapter](../chapter/README.md) and the [chord diagram](../chord.typ) use the repository's existing assets.

## Run from the repository root

```sh
export CARGO_TARGET_DIR="$PWD/target/viewer"
V=examples/viewer/Cargo.toml
cargo run --locked --manifest-path "$V" -- --headless
cargo run --locked --manifest-path "$V" -- --headless examples/chord.typ
cargo run --locked --manifest-path "$V" -- --headless examples/chapter/chapter.typ --font-dir examples/chapter
```

The default input and font directory are relative to the example manifest. For your own trusted project supply a local `.typ` entry point and optionally `--font-dir DIR`. The importer uses the entry's parent as project root and does not search system fonts. Compilation has no sandbox or hard memory ceiling. Do not open untrusted files.

For each one-based physical page the example requests the top-left 512 × 512 device pixels at 1.25 and 2 px/pt. Smaller pages clip the window. Look for ten delivered frames for the default chapter. Each line gives the actual dimensions, the center mapped into page and logical coordinates, the page-local ticket generation and the retained view bytes. The final counters distinguish superseded pending jobs, cancellation signals, discarded replies and consumed frames. The sequential demonstration normally has zero replacements. Run the barrier tests below to exercise contention.

## Trace one request

1. [main.rs](src/main.rs) parses the project, submits a view and waits for the matching result. Blocking receive suits this terminal probe. A window event loop should consume results asynchronously.
2. [viewport.rs](src/viewport.rs) converts a zero-based page index and page-relative logical edges. Multiply edges by the device pixel ratio, round the start down and end up, then intersect with the engine's rounded page dimensions. Only the intersection consumes the target budget.
3. [host.rs](src/host.rs) keeps one worker, one replaceable pending job and one completed result. The worker owns the compiled document, prepares one physical page and borrows it in a session until the page changes. A new project instance, input revision or layout revision triggers compilation. Change the revision explicitly when inputs change. The probe does not watch files.
4. A new intent cancels any registered ticket. The worker checks identity again when registering and before delivery. A receiver must present the exact request key, including the worker, open project, revisions, sequence, page, viewport and pixel limit. It receives owned tightly packed premultiplied RGBA8 only after successful commit. Closing discards pending work and replies, cancels the active ticket and joins the worker. Compilation and import can finish before shutdown returns.

The view retains at most 2 MiB of tiles. The terminal's target cap is 262,144 pixels (1 MiB RGBA). CPU defaults also apply. These bounds exclude the compiler, prepared data, outstanding consumer buffers and allocator overhead. See [measurements and tradeoffs](../../docs/decisions/viewer-example.md).

## Reproduce the checks

```sh
export CARGO_TARGET_DIR="$PWD/target/viewer"
V=examples/viewer/Cargo.toml
cargo fmt --manifest-path "$V" --all -- --check
cargo clippy --manifest-path "$V" --locked --all-targets --all-features -- -D warnings
cargo test --manifest-path "$V" --locked --all-features
cargo test --manifest-path "$V" --locked compare_direct_and_queued -- --nocapture --test-threads=1
cargo test --manifest-path "$V" --locked replacement_before_and_after_registration -- --nocapture
cargo deny --manifest-path "$V" --locked --all-features --config deny.toml check
```

Use cargo-deny 0.22.2 for parity with the pinned [viewer workflow](../../.github/workflows/viewer.yml). The example has its own lockfile and mirrors the root Typst compatibility patch. Root workspace checks do not run the example. The Linux workflow checks both its code and its dependency graph on relevant changes.

The tests compare every byte in 48 off-grid windows against whole-page draws, check transparent and half-alpha samples, force late replies and test pixel limits, device scale, navigation and shutdown. Timings are diagnostics with no speed threshold.
