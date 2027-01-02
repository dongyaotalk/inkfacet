# Contributing to InkFacet

Contributions and reports are welcome in English or Chinese. 欢迎使用中文提交问题和贡献。请先阅读[开发路线](docs/roadmap.md)，用最小可公开样例复现问题，并在提交前运行本页的检查命令。

## Start with one task issue

Follow [WORKFLOW.md](WORKFLOW.md) before editing. Claim an [implementation task](https://github.com/dongyaotalk/inkfacet/issues/new?template=work-item.yml), record the owner, branch, task ID and exact paths, then wait for the `claimed` label. Open one PR against main with a standalone `Closes #N` line and the matching task ID. Never push directly to main.

先认领任务 Issue，写明负责人、分支和文件范围，获得 `claimed` 标签后再开发。PR 必须关闭唯一的在先任务。详见[协作流程](WORKFLOW.md)。

## Pick a small change

Read the [architecture](docs/architecture.md) and [roadmap](docs/roadmap.md). A useful first contribution is a tiny hand-built page in [raster tests](crates/render-cpu/tests/raster.rs) that exposes a specific drawing error. For a change to the scene model, new dependency or feature spanning several crates, start with a proposal describing the use case and a testable result.

1. Fork the repository, clone your fork and create a topic branch from current `main`.
2. Install [rustup](https://rustup.rs/), your platform linker, Python 3.10+ and Git. Rustup reads the pinned toolchain automatically. Bash is needed for the combined check.
3. Reproduce the problem on the original revision. Write the smallest failing example and then change the implementation.
4. Run the relevant crate tests during development and the full checks before requesting review.

```sh
cargo fmt --all
cargo test --locked -p inkfacet-render-cpu
bash scripts/check.sh
```

Without Bash, run the following commands and check a fresh Typst page and demo output using the [README](README.md).

```sh
python3 -m unittest discover -s scripts/tests
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --workspace --release --locked
python3 scripts/check-project.py
```

## Review standard

Use the [Rust acceptance criteria](WORKFLOW.md#rust-acceptance) to review ownership, types, test doubles, and recovery after failures. 按[四项验收准则](WORKFLOW.md#rust-变更验收)核对数据流向、类型边界、能力契约、资源生命周期与故障恢复。
- Include the observed behavior, exact command and environment. List skipped checks and remaining limitations. Keep changes unrelated to the fix out of the diff.
- For pixels, state the expected color, object location or tolerance and its reason. Include the original scale and another scale. Do not hide regressions by regenerating reference images.
- Prefer original reduced fixtures. Record origin, version, hash, transformation and permission to redistribute any external asset. Never upload confidential documents or private conversation links.
- Update both README files for changes to user-visible behavior. For architectural decisions, use the [decision template](docs/decisions/template.md).
- Review all generated changes including those made with [coding assistants](docs/ai-workflow.md). You are responsible for provenance, behavior and tests.

Please follow the [code of conduct](CODE_OF_CONDUCT.md) and report vulnerabilities [privately](SECURITY.md). Contributions to the original code and documentation are offered under the project's MIT OR Apache-2.0 terms. Identify third-party exceptions explicitly.
