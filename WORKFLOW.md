# Issue first, then a pull request

Every change to `main` starts with one earlier, open, claimed [implementation task](https://github.com/dongyaotalk/inkfacet/issues/new?template=work-item.yml). This applies to code, documentation, workflows and AI-assisted changes. Suggestions and bug reports may lead to a separate, bounded implementation task.

## 1. Claim the task

- Search for an existing task. Use the task form or the [Markdown task brief](docs/task-template.md). State an observable problem and how to verify the fix.
- Keep the headings `### Task ID`, `### Owner`, `### Branch` and `### Allowed write files`. Give a stable lowercase slug, the PR author's `@login`, the exact source branch and one exact repository-relative file per line. No lists, globs or directories. Include both sides of renames.
- Wait for a maintainer to check ownership, overlap and scope and add `claimed`. Only one writer should own a path at a time. If the scope changes, agree on it and edit the task before expanding the patch. Keep unrelated tasks separate.

## 2. Work from accepted main

Fetch the upstream `main`, check your worktree and create the named branch. For example, for an existing task owned by you in a clone of the upstream repository:

```sh
git status --short --branch
git fetch origin main
git switch --no-track -c fix/clipped-image origin/main
```

In a fork, start from the upstream remote and push only the topic branch to your fork. Use focused commits such as `fix(cpu): align the image with the viewport`. Run `bash scripts/check.sh` and inspect `git diff --check`, the staged patch and untracked files. Keep private inputs out of Git.

## 3. Open one PR

Target `main`. Fill the [PR template](.github/PULL_REQUEST_TEMPLATE.md) and place one real GitHub closing line at the top. For example, if the task is issue 42 with task ID `clipped-image`, start the body with the following text.

```text
Closes #42

### Task ID

clipped-image

### Change / 变更
```

A plain mention, a code block or a later Issue cannot establish the required relationship. A late Issue requires a new PR. Treat automated dependency PRs without prior tasks as suggestions. Claim a task first and submit a separate compliant PR for any update you adopt. No bot exemption is built in.

## 4. Verify and merge

The [contract workflow](.github/workflows/pr-contract.yml) runs only the base revision's [validator](scripts/check_pr_contract.py) with read-only access. It checks the native closing relation, timestamps, open state, claimed label, author, branch, task ID and paginated file list. It never checks out the proposed code. To reproduce against an open PR on a trusted checkout, log in to GitHub CLI and run `python3 scripts/check_pr_contract.py 42` using the **PR** number.

PR edits and new commits trigger validation. Issue-only edits may leave an earlier result visible. After any task change, edit the PR description to trigger a fresh run and recheck before merge. No status check substitutes for reviewing the actual scope or behavior.

Protect `main` against direct pushes, deletions and force pushes. Require an up-to-date branch and green `pr-contract`, `Linux checks`, `Tests on windows-latest` and `Licenses, sources and advisories`. Resolve conversations before merging. Do not invent a human approval or use a bypass. The repository owner can merge a fully checked PR without self-approval. Merge only with authorization. Confirm the issue closed and verify the resulting main checks.

### macOS compatibility

Ordinary PRs and pushes to main run Linux and Windows, without queuing a macOS runner. The [macOS workflow](.github/workflows/macos-compat.yml) runs daily at 03:17 UTC, on manual dispatch, and on PRs changing either the routine or macOS CI workflow. For Apple-specific changes, dispatch it on the topic branch and verify the tested commit before merge. CI workflow edits must pass the macOS check when it runs. Record the exact run and SHA; do not count an absent run as a pass. A scheduled failure needs investigation, but is not a pending check on unrelated PRs. The PR contract, dependency checks, Fixed Typst fixtures policy and local checks are unchanged.

A release candidate must pass macOS separately on the exact commit; see the [release checklist](docs/release.md). Do not wait for an unrelated nightly run in a routine task.

## Rust acceptance

For each Rust change, write the expected behavior and a failure case in the issue before implementation. In the PR, cite the relevant symbol or test for each criterion, or explain why it does not apply. Reviewers check the evidence against the diff before accepting the change. CI verifies the task and runs tests. These design judgments require review.

| Criterion | Acceptance evidence |
| --- | --- |
| Data flow | Identify who owns the data and how long consumers need it. Prefer `&T` for reads, `&mut T` for exclusive changes and a move when ownership transfers. For each added or changed `.clone()`, explain why borrowing or moving falls short, what gets copied or shared and the cost. For raster data, distinguish a shared resource handle from a new pixel buffer and account for peak memory. |
| Type boundaries | Put state-specific data in enum variants so contradictory states cannot be constructed. Use `Option` for expected absence and `Result` for failure. Never use `.unwrap()` in business logic or at external input boundaries. Handle errors explicitly or propagate them with `?`. Test the returned error and the state left behind after invalid input. |
| Capability contracts | Define or reuse a small trait for a replaceable dependency before implementing the module. Keep implementation data private. Have the real adapter and a test double implement the same trait. Inject the double into the unchanged caller, exercise success and deterministic failure offline, and assert the specified recovery, stop or continuation behavior. |
| Resource lifecycle and failure recovery | Identify who acquires and releases each resource. Test normal completion and applicable cancellation, timeout, error or disconnect paths with a reproducible fault. Verify each owned resource is released once or explicitly transferred, stale work cannot commit, and existing user data stays intact. Check the final state and a safe retry, resumption or stop. Report cleanup failures and leftovers alongside the original error. |

**Example.** The [recipe tests](crates/edition-input/tests/recipe_io.rs) pass a `FailingReader` implementing `Read` into `read_recipe_bounded` and check `RecipeIoErrorKind::ReadFailed` at `$`. In the [PNG output tests](crates/cli/src/output.rs), `FailOnce` implements `Write` and fails on the first `IDAT` write. The test checks that the fault fired and `encode` returned an error. Keep the separate checks for partial files and preservation of existing outputs.

**Recovery test.** In the [output tests](crates/cli/src/output.rs), `rollback_preserves_a_replacement_and_reports_its_path` protects a replacement file. `rollback_failure_reports_both_errors_and_the_residual_file` fails the second link and denies rollback of the first. It checks both errors, the remaining path and contents, and the absence of a second output.

### Rust 变更验收

设计时先在 Issue 中写明预期行为和失败场景。提交 PR 时逐项列出代码位置或测试名，不适用的项目写明原因。审阅者在验收前对照改动核实证据。CI 检查任务关联并运行测试，以下设计判断由审阅者把关。

| 验收项 | 通过条件 |
| --- | --- |
| 数据流向 | 说明数据归谁所有、使用方需要持有多久。只读优先用 `&T`，独占修改用 `&mut T`，移交所有权时优先移动。对每处新增或改动的 `.clone()`，解释为何不能借用或移动、复制了哪些数据或共享了什么句柄，以及成本。光栅数据要区分共享资源句柄和复制整块像素缓冲区，核对内存峰值。 |
| 类型边界 | 用带数据的枚举让每种状态只携带合法数据，避免构造矛盾状态。用 `Option` 表达允许的缺失，用 `Result` 表达失败。业务逻辑和外部输入边界禁用 `.unwrap()`，显式处理错误或用 `?` 传递。用非法输入测试返回的错误和失败后的状态。 |
| 能力契约 | 搭模块前先为可替换的依赖定义或复用小型 Trait，隐藏实现内部数据。真实实现和测试替身显式实现同一 Trait。向同一调用方注入替身，无需改动业务逻辑即可离线复现成功与失败，并断言随后按约定恢复、停止或继续。 |
| 资源生命周期与故障恢复 | 明确资源由谁获取、由谁释放。覆盖正常结束，并可重复地模拟适用的取消、超时、出错或断连场景。验证自有资源只释放一次或明确移交，过期任务不能提交结果，已有用户数据完好。核对终态，并验证能安全重试、恢复或停止。清理失败时同时报告原始错误、清理错误和残留资源。 |

**验收示例**　[配方测试](crates/edition-input/tests/recipe_io.rs)向 `read_recipe_bounded` 传入实现 `Read` 的 `FailingReader`，核对错误类型 `RecipeIoErrorKind::ReadFailed` 和路径 `$`。[PNG 输出测试](crates/cli/src/output.rs)中的 `FailOnce` 实现 `Write`，在首次写入 `IDAT` 时失败。测试既要确认注入点被触发，也要确认 `encode` 返回错误。另用文件测试核对没有残留半成品，也未覆盖已有输出。

**恢复测试**　[输出测试](crates/cli/src/output.rs)中的 `rollback_preserves_a_replacement_and_reports_its_path` 验证回滚不会误删已被替换的文件。`rollback_failure_reports_both_errors_and_the_residual_file` 模拟第二个文件链接失败、首个文件回滚被拒，核对两项错误、残留文件的路径与内容，以及第二个文件没有生成。

## 中文速查

先创建或认领开发任务 Issue，填写负责人、分支、任务 ID 和逐行精确文件清单。维护者确认并添加 `claimed` 后，从最新主分支创建任务分支。按范围开发和测试，提交 PR 时单独写一行 `Closes #编号`，并填写同一任务 ID。先开 PR 后补 Issue 无效。更新任务范围后重新触发检查。通过全部必需检查并获得合并授权后才可合并，不直接推送主分支。

普通 PR 与 main 不等待远程 macOS；工作流变更、Apple 专项和候选发布按上方规则验证，不能把未运行写成已通过。
