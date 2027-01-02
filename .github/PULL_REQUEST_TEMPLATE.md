Closes #<issue-number>

### Task ID

<copy the exact slug from the claimed task>

### Change / 变更

Explain the result, motivation and exclusions. Keep the standalone closing line above.

### Verification / 验证

List commands, platform, outcomes and skipped checks. For rendering changes, include the object, scale, before/after evidence and regression test.

### Rust acceptance / Rust 验收

Cite a symbol or test for each item, or explain N/A. 逐项给出代码位置或测试名，不适用时说明原因。

- [ ] Data flow / 数据流向 — Identify owners and justify each changed `.clone()` and its cost. 说明所有权、借用选择及每处新增或改动的克隆成本与理由。
- [ ] Type boundaries / 类型边界 — Show enum states, `Option` and `Result` handling, and invalid-input tests. No `.unwrap()` in business logic or at input boundaries. 说明合法状态、缺失和错误处理及非法输入测试，核对业务逻辑和外部输入边界未用 `.unwrap()`。
- [ ] Capability contracts / 能力契约 — Name the trait, its implementations and the failure test. 列出同一 Trait 的真实实现与测试替身，说明注入失败后断言的行为。
- [ ] Resource lifecycle and failure recovery / 资源生命周期与故障恢复 — Cite a fault test and its assertions on cleanup, data integrity and recovery or safe shutdown. 列出故障测试，说明如何断言资源释放、数据完好和恢复或安全停止。

### Final checks / 提交前核对

- [ ] The open task predates the PR, is labeled claimed and identifies my GitHub login and branch.
- [ ] Every changed path, including both sides of renames, is declared in the task.
- [ ] I reviewed the entire diff, including generated code. Tests and documentation reflect the change.
- [ ] New assets have sources and redistribution terms. No private files or credentials are included.
