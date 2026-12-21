# InkFacet · 墨棱

[简体中文](README.zh-CN.md) · [Architecture](docs/architecture.md) · [Roadmap](docs/roadmap.md) · [Contribute](CONTRIBUTING.md)

[![CI](https://github.com/dongyaotalk/inkfacet/actions/workflows/ci.yml/badge.svg)](https://github.com/dongyaotalk/inkfacet/actions/workflows/ci.yml)
[![Dependencies](https://github.com/dongyaotalk/inkfacet/actions/workflows/dependencies.yml/badge.svg)](https://github.com/dongyaotalk/inkfacet/actions/workflows/dependencies.yml)

InkFacet is an experimental Rust renderer for fixed pages. Give it an owned scene of positioned glyphs, shapes and images. It can draw the entire page or a rectangular region on the CPU, with no PDF intermediary.

**Try the built-in page.** The preview below comes from the phase A CLI. The text and formula are positioned by hand. The [separate Typst experiment](tools/reference/README.md) compiles an original page and compares an independently redrawn text and math fragment to official reference images. The CLI still accepts only the built-in scene.

![Circle and chord. A Chinese geometry page shows that a circle of radius 5 with a chord 3 units from its center has chord length 8.](examples/circle-and-chord.png)

## Draw your first page

Install [Rust with rustup](https://rustup.rs/) and a native linker. The checkout pins Rust in [rust-toolchain.toml](rust-toolchain.toml). The first build downloads dependencies. The demo embeds a small font subset and needs no system fonts.

```sh
git clone https://github.com/dongyaotalk/inkfacet.git
cd inkfacet
cargo run --locked -- demo circle.png
```

Open `circle.png` in the current directory. The default page is 960 × 540 pixels. Use a fresh filename on each run. Existing files are protected.

```sh
cargo run --locked -- demo circle-2x.png --scale 2
cargo run --locked -- --help
```

Scale is measured in pixels per point. The second image is 1920 × 1080. The CLI accepts only the bundled demo and limits the target to 16,777,216 pixels. It does not load documents, shape arbitrary text or accept untrusted input.

## What works today

| Layer | Available in the prototype |
| --- | --- |
| [Scene](crates/scene/src/lib.rs) | Ordered drawing commands, owned resources and checked target dimensions |
| [CPU renderer](crates/render-cpu/src/lib.rs) | Static outline glyphs, affine groups, circles, polylines, Bézier paths, stroke caps and joins, nested clips, premultiplied RGBA images and PNG encoding |
| [Rust tests](crates/render-cpu/tests/raster.rs) | An example of drawing a 512 × 512 region of a 16,384 × 16,384 pixel page within a target budget |
| [CLI sample](crates/cli/src/demo.rs) | A reproducible Chinese geometry plate at different scales |

The Rust interfaces are internal and may change. The target pixel limit does not cap total process memory. Typst, PDF, EPUB, Web reflow, GPU rendering and reader integration remain on the [roadmap](docs/roadmap.md).

[Phase A results](docs/decisions/0002-phase-a.md) include allocation traces for two panned viewports. Each used a 1 MiB target and 256 KiB mask. The [fixed grid](docs/decisions/0003-grid.md) now matches same-page crops exactly in the tested cases, with additional temporary tile storage.

For repeated draws use [PreparedPage](crates/render-cpu/src/prepare.rs). An optional bounded view reuses visible cells while panning. See [measurements and memory limits](docs/decisions/0004-prepared.md).

[Phase B results](docs/decisions/0005-phase-b.md) cover hand-placed formulas, combining marks and ordinary spaces. The renderer accepts positioned static outlines only. Variable, color, SVG and bitmap faces are outside this subset.

## Develop

```sh
cargo test --workspace --locked
bash scripts/check.sh
```

The full check uses Bash, Python 3.10+, Git, rustfmt and Clippy. It runs tests, builds the release CLI, exercises a successful render and an over-budget request, and checks local documentation and fixtures.

Start with the [contributor guide](CONTRIBUTING.md), [AI-assisted development guide](docs/ai-workflow.md) or [security policy](SECURITY.md).

## Coding with DeepSeek

See [DeepSeek setup](DEEPSEEK.md) for a session-only Claude Code launcher and an offline check. Follow [AGENTS.md](AGENTS.md) and the [issue-first workflow](WORKFLOW.md). Claim the task before editing and run `bash scripts/check.sh` before the PR. Rendering requires no model credentials.

## License

Original code and documentation are available under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option. The [sample font](examples/fonts/README.md) has its own SIL OFL 1.1 terms. See [third-party notices](THIRD_PARTY.md).
