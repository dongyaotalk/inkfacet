# Security policy

InkFacet is a development prototype. Version `0.1.0` is an initial source-only Developer Preview; there is no long-term maintenance branch, and security fixes still target the current `main` branch. Do not rely on this release for a stability or support guarantee.

## Report a vulnerability

Use [GitHub's private vulnerability reporting form](https://github.com/dongyaotalk/inkfacet/security/advisories/new). Please do not post sensitive reproductions in public issues or pull requests. If private reporting is unavailable, ask for a private contact channel in a public issue without disclosing the vulnerability.

Include the commit, platform, minimal synthetic input, observed behavior and impact. Remove personal paths, tokens and private documents. Coordinate public disclosure with the maintainer. We will aim to acknowledge reports within seven days.

## Trust boundary

The CLI accepts a local Typst project, restricted Markdown input or a built-in scene, and the read-only `inspect` command accepts restricted chapter HTML/JSON. The [compiler adapter](docs/decisions/0007-typst.md) and chapter asset/font host are for trusted, stable local input trees and fonts: the host canonicalizes one controlled root, rejects unsafe relative paths, symlinks, non-regular entries, case conflicts and media/animation/ICC violations, and limits diagnostics and font directory scans, while `inspect` creates no outputs and prints no full text. It does not perform shaping or layout for font preflight and never falls back to system fonts. Typst still depends indirectly on the unmaintained ttf-parser. File canonicalization, component checks and bounded reads assume no concurrent filesystem changes and are not atomic against a hostile concurrent writer. The library expects trusted scenes and resources. Use a trusted output directory that supports hard links. A forced shutdown may leave a temporary file. The pixel limit covers the render target. See the [CLI budgets](docs/decisions/0008-phase-c.md) and [decision 0024](docs/decisions/0024-chapter-assets.md). Decoded assets, clip masks, temporary buffers, font parsing, image decoders and encoding can consume additional memory. No process isolation, execution timeout or total-memory guarantee is provided. Do not expose this prototype as an untrusted document service.

InkFacet 仍处于开发阶段。`0.1.0` 是首个仅提供源代码的开发者预览；项目不承诺长期维护分支，安全修复仍针对当前 `main` 分支。安全问题请使用上方私密报告入口，勿将敏感文件、个人路径或漏洞细节贴到公开讨论区。请仅处理可信本地工程、章节输入与字体，输出目录应可信且支持硬链接；`inspect` 为只读预检，不创建输出也不回显全文，字体覆盖只检查静态 `cmap`，不进行排版塑形或系统字体回退。
