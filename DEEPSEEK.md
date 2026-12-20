# DeepSeek for InkFacet · 开发指引

Use DeepSeek as a coding assistant from a trusted InkFacet checkout. The renderer, Rust build and CI do not require an API key. Start with [AGENTS.md](AGENTS.md), [WORKFLOW.md](WORKFLOW.md) and the [task brief](docs/task-template.md).

## Quick start

The [launcher](scripts/deepseek.py) uses Python 3.10+, a local [Claude Code CLI](https://code.claude.com/docs/en/setup) and the [official DeepSeek Anthropic-compatible endpoint](https://api-docs.deepseek.com/quick_start/agent_integrations/claude_code/). Provide your own [DeepSeek API key](https://platform.deepseek.com/api_keys). Do not paste it into a prompt, command line, GitHub issue or file in this checkout.

```sh
python3 scripts/deepseek.py --check
python3 scripts/deepseek.py --ask-key
```

The first command checks PATH and whether `DEEPSEEK_API_KEY` is set. It makes no request and does not validate the key. Exit code 1 means the CLI or environment key is missing. If the CLI is present, the second command prompts for a key without echoing it in an interactive terminal. A key supplied by a local secret manager as `DEEPSEEK_API_KEY` also works without `--ask-key`.

```sh
python3 scripts/deepseek.py
python3 scripts/deepseek.py --model deepseek-v4-pro
python3 scripts/deepseek.py --print "Read WORKFLOW.md and summarize the checks. Do not edit files."
```

These commands start a real session or send a prompt and can incur provider charges. The default model is `deepseek-flash` with the Claude Code `[1m]` context suffix. The optional Pro selection changes the main, Sonnet and Opus model settings. Haiku and helper tasks use Flash. The launcher runs in the checkout root with per-process settings and does not write global configuration. It preserves the CLI's own permission prompts.

## Data boundary

Prompts, selected files, instructions, tool results and other context the client collects can reach DeepSeek. Inspect local hooks, plugins and settings first. The CLI can see the credentials in its environment. Use a trusted client and limit the workspace to redistributable inputs. An ignored file can still be read by local tools. Do not enable automatic tool approval or expose private fixtures, tokens or personal paths.

## Issue-first session

1. Confirm an earlier open task labeled `claimed` with the correct GitHub owner, task ID, branch and exact paths. Start from current main. If you only need analysis, stay read-only.
2. Give the assistant the public task number and a minimal reproduction. Request focused tests and inspect the patch. AI output never counts as a human approval.
3. Run `bash scripts/check.sh` and `git diff --check`. Use the [PR template](.github/PULL_REQUEST_TEMPLATE.md) with one standalone `Closes #N` line and the same task ID. Never push to main.
4. A trusted checkout can run `python3 scripts/check_pr_contract.py N` with the PR number. Verify all required checks on GitHub before an authorized merge.

## 中文使用说明

在项目根目录执行 `python3 scripts/deepseek.py --check` 做离线自检。若已安装 Claude Code，但没有设置环境变量，可用 `python3 scripts/deepseek.py --ask-key` 在终端隐藏输入密钥。默认使用 Flash，也可以追加 `--model deepseek-v4-pro`。正式启动后，提示词、文件内容和工具输出可能发往服务商并产生费用。启动器不修改全局模型设置。

建议在会话开始时提供这段任务说明，并把编号替换成实际任务。

> 读取 AGENTS.md 和 WORKFLOW.md。先核对任务 Issue、认领状态、负责人、分支和准确的文件范围。缺少信息时只分析，不动文件。用最小样例复现问题并写测试。提交前运行本地检查，说明未验证项，按模板准备仅关联这一项任务的 PR。不要直接推送 main，也不要输出密钥。

若使用 [DeepSeek Harness](https://github.com/deepseek-ai/deepseek-harness/blob/master/docs/user/guide/index.md)，在客户端选择此仓库目录作为工作区，按其[提供商指引](https://github.com/deepseek-ai/deepseek-harness/blob/master/docs/user/guide/providers.md)配置账户。若使用 Codex，可参考 [DeepSeek 官方 Codex 配置](https://api-docs.deepseek.com/quick_start/agent_integrations/codex/)。这两种客户端使用各自的设置。上面的命令仅用于 Claude Code。无论使用哪种客户端，都应确认加载了仓库指令。

## Offline tests

```sh
python3 -m unittest scripts.tests.test_deepseek -v
```

The checks use a fake executable or mock process. They verify argument handling, scoped environment, exit status and redaction without a live account. API availability, billing and model access require separate verification.
