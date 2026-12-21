# InkFacet · 墨棱

[English](README.md) · [架构](docs/architecture.md) · [开发路线](docs/roadmap.md) · [贡献指南](CONTRIBUTING.md)

[![CI](https://github.com/dongyaotalk/inkfacet/actions/workflows/ci.yml/badge.svg)](https://github.com/dongyaotalk/inkfacet/actions/workflows/ci.yml)
[![依赖检查](https://github.com/dongyaotalk/inkfacet/actions/workflows/dependencies.yml/badge.svg)](https://github.com/dongyaotalk/inkfacet/actions/workflows/dependencies.yml)

墨棱是一个使用 Rust 开发的实验性固定页渲染引擎。它接收已经定位的字形、图形和图片，通过 CPU 直接绘制整页或局部区域，无需生成中间 PDF。

**下面是第一阶段命令行程序绘制的《圆与弦》。** 示例使用手工定位的文字和公式，[独立的 Typst 对照实验](tools/reference/README.md)可编译原创页面，对照官方参考图验证文字与公式片段的独立重绘。CLI 仍只支持内置场景。

![圆与弦。半径为 5，圆心到弦的距离为 3，弦长为 8。](examples/circle-and-chord.png)

## 绘制第一页

使用 [rustup](https://rustup.rs/) 安装 Rust，并准备系统链接器。工程通过 [rust-toolchain.toml](rust-toolchain.toml) 固定工具链。首次构建需要下载依赖，示例已内嵌所需的字体子集。

```sh
git clone https://github.com/dongyaotalk/inkfacet.git
cd inkfacet
cargo run --locked -- demo circle.png
```

打开当前目录的 `circle.png`，默认尺寸为 960 × 540 像素。每次运行请使用新的文件名，程序会拒绝覆盖已有文件。

```sh
cargo run --locked -- demo circle-2x.png --scale 2
cargo run --locked -- --help
```

倍率表示每个排版点对应的像素数。第二张图片的尺寸为 1920 × 1080。CLI 当前只绘制内置示例，目标画布上限为 16,777,216 像素，不读取外部文档。

## 当前进度

| 模块 | 已实现 |
| --- | --- |
| [页面场景](crates/scene/src/lib.rs) | 有序绘制指令、独立资源、画布尺寸和像素预算预检 |
| [CPU 绘制](crates/render-cpu/src/lib.rs) | 静态字形轮廓、仿射变换组、圆、折线、贝塞尔路径、描边端点与连接、嵌套裁剪、预乘 RGBA 图片、PNG 编码 |
| [局部绘制测试](crates/render-cpu/tests/raster.rs) | 在整页 16,384 × 16,384 像素超过预算时，直接绘制 512 × 512 的可见区域 |
| [示例源代码](crates/cli/src/demo.rs) | 可在不同倍率下重绘的中文几何图文页 |

Rust 接口尚未稳定，画布预算不代表整个进程的内存上限。通用文字塑形、Typst 导入、PDF、EPUB、网页重排、GPU 和阅读器集成都在[后续计划](docs/roadmap.md)中。

[第一阶段实测](docs/decisions/0002-phase-a.md)记录了两个平移视口的分配。每次目标画布占 1 MiB，遮罩占 256 KiB。第二阶段采用[固定栅格](docs/decisions/0003-grid.md)，增加临时分块缓冲，同页拼接和裁切用例已逐像素一致。

重复绘制可用 [PreparedPage](crates/render-cpu/src/prepare.rs) 复用字形轮廓和图片，连续平移可选择保留当前视口的分块。详见[实测与预算](docs/decisions/0004-prepared.md)。

[第二阶段结果](docs/decisions/0005-phase-b.md)涵盖手工定位的多段公式、组合重音和普通空格。当前绘制器只接收已定位的静态字形轮廓，暂不支持可变、彩色、SVG 或位图字体。

## 参与开发

```sh
cargo test --workspace --locked
bash scripts/check.sh
```

完整检查需要 Bash、Python 3.10 以上版本、Git、rustfmt 和 Clippy。脚本执行测试、Release 构建、CLI 正反例、文档链接与样本校验。

欢迎用中文或英文提交问题和贡献。可从[贡献指南](CONTRIBUTING.md)、[AI 辅助开发手册](docs/ai-workflow.md)或[安全报告指引](SECURITY.md)开始。

## 使用 DeepSeek 辅助开发

[DeepSeek 使用说明](DEEPSEEK.md)提供 Claude Code 单次会话启动器、离线自检及其他客户端的配置参考。请先阅读 [AGENTS.md](AGENTS.md) 和[协作流程](WORKFLOW.md)，认领 Issue 后再开发，提交 PR 前运行 `bash scripts/check.sh`。运行渲染器无需模型密钥。

## 许可

原创代码和文档采用 [MIT](LICENSE-MIT) 或 [Apache-2.0](LICENSE-APACHE) 双许可，可任选其一。[示例字体](examples/fonts/README.md) 单独遵循 SIL OFL 1.1，详见[第三方材料说明](THIRD_PARTY.md)。
