# InkFacet · 墨棱

[简体中文](README.zh-CN.md) · [Architecture](docs/architecture.md) · [Roadmap](docs/roadmap.md) · [Contribute](CONTRIBUTING.md)

[![CI](https://github.com/dongyaotalk/inkfacet/actions/workflows/ci.yml/badge.svg)](https://github.com/dongyaotalk/inkfacet/actions/workflows/ci.yml)
[![Dependencies](https://github.com/dongyaotalk/inkfacet/actions/workflows/dependencies.yml/badge.svg)](https://github.com/dongyaotalk/inkfacet/actions/workflows/dependencies.yml)

**Draw a page once, then zoom in on any part of it.** InkFacet is a Rust library for building document previews and readers. Give it a page with text, formulas, diagrams and images already in position. It draws the whole page or just the visible rectangle on the CPU and returns pixels or a PNG.

Imagine a reader zooming in on the square root in this geometry lesson. You can redraw the formula at a higher resolution while keeping the chord and labels at the same page coordinates. No new layout pass or intermediate PDF is needed.

![Circle and chord. A Chinese geometry lesson with a labeled diagram and the formula for chord length.](examples/circle-and-chord.png)

*The built-in example uses [hand-positioned objects](crates/cli/src/demo.rs). This early preview differs slightly at antialiased edges from current output.*

## Try the example

Install [Rust](https://rustup.rs/) and a native linker. The [toolchain](rust-toolchain.toml) is pinned. The first build downloads dependencies. The sample font is included.

```sh
git clone https://github.com/dongyaotalk/inkfacet.git
cd inkfacet
cargo run --locked -- demo circle.png
cargo run --locked -- demo circle-2x.png --scale 2
```

Open both files in the current directory. The same 960 × 540 pt page becomes a 960 × 540 or 1920 × 1080 pixel image. Scale is pixels per point. Choose new names on a second run. Existing files are protected.

## Choose an entry point

| Goal | Start here |
| --- | --- |
| Produce a sample PNG | The CLI currently draws only the built-in page. The target limit is 16,777,216 pixels. |
| Draw a page from Rust | Build a [PageScene](crates/scene/src/lib.rs) with positioned static glyphs, paths, clips and premultiplied images. Call [render](crates/render-cpu/src/lib.rs) with a scale and optional region. |
| Pan and zoom | Prepare a [snapshot](crates/render-cpu/src/prepare.rs) once, drop the input and request new views. A [bounded view](crates/render-cpu/tests/prepared.rs) can reuse visible tiles at the same scale. |
| Evaluate Typst input | The [separate experiment](tools/reference/README.md) compares a fixed text and math fragment with official images. The [Rust compiler adapter](crates/import-typst/src/lib.rs) can also compile trusted projects and select a physical page. Conversion to drawing commands is in development. |

**Why draw a region?** A 16,384 × 16,384 RGBA8 page takes 1 GiB. A [512 × 512 viewport](crates/render-cpu/tests/raster.rs) needs a 1 MiB output. Temporary tiles, masks, source data and encoding cost extra. See [measurements and limits](docs/decisions/0005-phase-b.md).

The Rust interfaces are experimental. Use trusted inputs. PDF and EPUB import, browser reflow, GPU drawing, variable fonts and color glyphs are outside the current scope.

[Long-page measurements](docs/decisions/0006-long-page.md) compare first draw, distant jumps and continuous zoom on a 512-row page.

## Contribute with or without AI

**Building, rendering and testing require no model account.** For coding assistance, choose a client and configure the model and credentials in that client. The repository supplies shared instructions and an optional DeepSeek launcher.

| Coding tool or model | Project entry point |
| --- | --- |
| OpenAI Codex | [AGENTS.md](AGENTS.md) |
| Claude Code · Claude | [CLAUDE.md](CLAUDE.md) |
| Gemini CLI · Gemini | [GEMINI.md](GEMINI.md) |
| GitHub Copilot · Cursor | [Copilot](.github/copilot-instructions.md) · [Cursor](.cursor/rules/inkfacet.mdc) |
| DeepSeek via Claude Code | [Session launcher and offline check](DEEPSEEK.md) |
| Other clients or local models | Supply [the same instructions](AGENTS.md) in the session. |

Keep secrets and private documents out of prompts. Review [data boundaries and task examples](docs/ai-workflow.md). Start with a [claimed Issue](WORKFLOW.md), then open one linked PR. Run the checks with Bash and Python 3.10+ before submission.

```sh
cargo test --workspace --locked
bash scripts/check.sh
```

## License and security

Original work is dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE). The [sample font](examples/fonts/README.md) uses SIL OFL 1.1. See [third-party notices](THIRD_PARTY.md) and [security reporting](SECURITY.md).
