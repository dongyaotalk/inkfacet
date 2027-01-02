# Task brief / 任务单

Copy this template into a new task issue and replace the example values. Follow the [workflow](../WORKFLOW.md) and keep these four headings intact.

### Task ID

clipped-image

### Owner

@username

### Branch

fix/clipped-image

### Allowed write files

crates/render-cpu/src/lib.rs
crates/render-cpu/tests/raster.rs

## Outcome / 目标

Who needs this, what is the observable result, and what should stay unchanged?

## Starting point / 基线

- Revision and existing edits
- Smallest reproduction, expected result and actual result
- Affected crate, resources and provenance

## Scope and acceptance / 范围与验收

- [ ] For Rust, record ownership and clone costs, legal states and errors, a trait-based failure test, and evidence of cleanup and recovery. 按[四项准则](../WORKFLOW.md#rust-变更验收)列出数据流向、类型边界、能力契约、资源生命周期与故障恢复的证据，不适用时说明原因。
- [ ] A focused test fails for the intended reason before the fix, if applicable.
- [ ] The implementation satisfies the positive case and a relevant negative case.
- [ ] Pixel changes have an object-level explanation. Interfaces and docs agree.
- [ ] Full checks pass, or skipped checks and concrete blockers are listed.

## Handoff / 交接

List the changed paths, actual commands, environment, results, risks, rollback option and next action. Mark assumptions and distinguish proposed interfaces from working code.
