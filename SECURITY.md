# Security policy

InkFacet is a development prototype. Version `0.1.0` is an initial source-only Developer Preview; there is no long-term maintenance branch, and security fixes still target the current `main` branch. Do not rely on this release for a stability or support guarantee.

## Report a vulnerability

Use [GitHub's private vulnerability reporting form](https://github.com/dongyaotalk/inkfacet/security/advisories/new). Please do not post sensitive reproductions in public issues or pull requests. If private reporting is unavailable, ask for a private contact channel in a public issue without disclosing the vulnerability.

Include the commit, platform, minimal synthetic input, observed behavior and impact. Remove personal paths, tokens and private documents. Coordinate public disclosure with the maintainer. We will aim to acknowledge reports within seven days.

## Trust boundary

The CLI accepts a local Typst project or a built-in scene. The [compiler adapter](docs/decisions/0007-typst.md) is for trusted, stable local input trees and fonts. Typst still depends indirectly on the unmaintained ttf-parser. File canonicalization assumes no concurrent filesystem changes. The library expects trusted scenes and resources. Use a trusted output directory that supports hard links. A forced shutdown may leave a temporary file. The pixel limit covers the render target. See the [CLI budgets](docs/decisions/0008-phase-c.md). Decoded assets, clip masks, temporary buffers, font parsing and encoding can consume additional memory. No process isolation, execution timeout or total-memory guarantee is provided. Do not expose this prototype as an untrusted document service.

InkFacet 仍处于开发阶段。`0.1.0` 是首个仅提供源代码的开发者预览；项目不承诺长期维护分支，安全修复仍针对当前 `main` 分支。安全问题请使用上方私密报告入口，勿将敏感文件、个人路径或漏洞细节贴到公开讨论区。请仅处理可信本地工程与字体，输出目录应可信且支持硬链接。
