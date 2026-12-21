# AI 辅助开发 · AI-assisted development

## Choose a client · 选择客户端

Rendering and tests run without a model. Configure your account, endpoint and model in your coding client. This repository provides task context. Only the optional DeepSeek helper sets provider variables for a child process.

| Client | Repository instructions | 开始方式 |
| --- | --- | --- |
| OpenAI Codex | [AGENTS.md](../AGENTS.md) | 在仓库根目录开始任务，核对当前分支与文件范围 |
| Claude Code | [CLAUDE.md](../CLAUDE.md) | 核对引用的项目规则，按客户端配置使用 Claude 或下方的 DeepSeek 启动器 |
| Gemini CLI | [GEMINI.md](../GEMINI.md) | 核对共享指令和任务目标 |
| GitHub Copilot | [Copilot instructions](../.github/copilot-instructions.md) | 检查本次会话引用的仓库指令 |
| Cursor | [Project rule](../.cursor/rules/inkfacet.mdc) | 在项目工作区核对规则和选定的上下文 |
| Other clients, including local models | [AGENTS.md](../AGENTS.md) · [WORKFLOW.md](../WORKFLOW.md) | 手动附上规则、任务编号与最小复现 |

Before editing, ask the assistant to identify the claimed issue, allowed files and verification commands. If instructions are missing, supply them explicitly. Only share public samples. Check which files, tool outputs and credentials the client or its plugins can access. Git ignore rules do not prevent local tools from reading a file.

先确认客户端连接的服务商和模型，以及它能读取的文件、工具输出和插件。账号、密钥与自动批准设置留在仓库外。远程会话可能产生费用，私有输入请用最小公开样本替代。首次可先要求助手只复述任务范围和验证命令。

### DeepSeek via Claude Code

Follow the [launcher guide](../DEEPSEEK.md). Run `python3 scripts/deepseek.py --check` to inspect the local client and environment without sending a prompt. Use `--ask-key` for a session key only when ready to connect. This helper does not configure other clients.

离线检查返回 1 时，请核对客户端和环境密钥。检查成功仅说明本地条件齐备。真实模型访问和费用需在对应服务商处确认。

## 一次任务怎样开始

1. 先按[协作流程](../WORKFLOW.md)认领一个在先 Issue。确认 `claimed`、任务 ID、负责人、分支和精确文件清单，再创建任务分支。查看 [README](../README.zh-CN.md)、[架构](architecture.md)、[当前路线](roadmap.md) 和 `git status -sb`，确认已有改动。选定一个可以观察或复现的目标。
2. 复制[任务单](task-template.md)到本地忽略的 `private/` 目录，或直接把内容附在公开 issue。公开任务不得含私人数据。
3. 先用最小测试证明问题存在。改动后跑同一个测试，说明前后差异。再跑 `bash scripts/check.sh`。命令失败时记录首个实际错误，保持测试的原始含义。
4. 检查 `git diff`、`git diff --cached` 和未跟踪文件。交接时附环境、命令、证据和未验证项。PR 首行写 `Closes #编号`，保留任务 ID，确认所有必需检查通过。不直接推送 main。需要长期保存的结论写入路线图或决定记录，临时会话内容留在本地。

## 可直接使用的任务

**接手项目**

> 先阅读 AGENTS.md 和 docs/roadmap.md。检查当前分支、未提交改动和测试。用自己的话区分已实现、计划中和未验证的能力。为我指定的问题给出最小复现，并在约定范围内实现和验证。

**修复绘制问题**

> 在 render-cpu 中构造一张跨越两个视口的手写页面，包含半透明图片和嵌套裁剪。以 1.25 倍比较局部绘制与整页裁切。先提供失败像素和原因，再做最小修复，补充回归测试。不要改写示例图来消除差异。

**验证上游接口**

> 按 A1 计划，用独立实验核对指定 Typst 版本的真实 Page、背景、字体和 FrameItem。记录版本、编译诊断和对照图来源。不要在生产 CLI 引入官方导出器，不要把实验当成已完成的导入器。

**审查改动**

> 只审查本次差异，不编辑。按影响排列问题，给出文件、位置、复现和最小修复建议。特别核对资源生命周期、字形坐标、遮罩预算、错误路径、样本来源和 README 承诺。没有证据的问题请标为待验证。

## Handoff for the next session

Record the goal, starting revision, changed paths, test commands with actual results, unsupported cases and the next action. Include the smallest useful failing input. Keep local notes out of the public tree. Never paste a full transcript or a token. An agent's summary is a lead to verify against the checkout, not proof of completion.
