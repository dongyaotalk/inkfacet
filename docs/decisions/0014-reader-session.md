# 0014 · 交互阅读会话层：分块级协作式取消与代次守卫

**Status** · Accepted

## Problem and constraints

交互式平移和缩放会快速连续发出视口与倍率请求。现有 `PreparedPage` 与 `View` 只在请求边界同步绘制：旧的高倍率或多分块请求一旦开始，就会继续为剩余 256 px 网格分块分配像素、扫描命令并栅格化；同时调用方没有代次编号，慢速旧结果可能在新的缩放或区域之后写回，覆盖最新视图或触发 `View::trim` 清空新倍率已经保留的分块。例如 1024 × 768 pt 的页面在 1× 下跨越 4 × 3 = 12 个分块；用户在第一块后缩放或平移时，剩余 11 块的工作不再有显示价值。

本决策受以下约束：

- 在 `inkfacet_scene::Error` 增加 `Cancelled`，`Display` 精确为 `"render cancelled"`；保持现有 `render`、`render_observed`、`PreparedPage::render_with` 与 `View` 接口不变。
- 取消是协作式的，只在目标分配前与分块边界检查；不引入线程、异步运行时、锁、外部 crate 或 `unsafe`，保持 `unsafe_code = "forbid"`。
- 取消不得绕过几何、区域、像素、单表面与工作内存预检；不得留下半成品分块；已写入 `View` 的合法同倍率分块必须保持完整、可见与预算内。
- 旧代次 `Ticket` 尝试通过会话渲染或提交结果时必须返回 `Err(Error::Cancelled)`，且不得触发 `View::trim`、清空新倍率保留分块或替换最近一次成功提交的活跃帧元数据。

## Alternatives and evidence

- **只在一次渲染开始前检查取消**：无法终止已经进入多块循环的旧请求，高倍率大页仍会绘制全部剩余分块；不能满足“分块级协作式取消”。因此除预检后的第一次检查外，在每个网格单元循环顶部以及 `Surface::Tile` 观察回调之后、`Pixmap` 分配之前再次检查。回调内取消也会在申请该分块像素前返回，同时总数严格只观察到一个 `Surface::Tile` 事件。
- **用闭包/trait object 作为取消谓词**：调用方可以表达任意条件，但引入泛型传播或动态分发，且难以跨线程序列化令牌。采用 `CancelToken(Arc<AtomicBool>)`，`clone()` 只增加引用计数，`cancel()` / `is_cancelled()` 使用 `Release` / `Acquire` 原子序，无锁且可跨线程共享；`unsafe_code = "forbid"` 下可用纯安全标准库实现。
- **直接中止线程或让渲染器轮询锁**：中止线程需要平台相关或 `unsafe` 机制，锁会增加争用；本仓库只有同步 CPU 绘制，协作式边界检查已能在分块粒度及时停止，且不改变绘制顺序、裁剪掩码或像素确定性。
- **把取消检查放在预检之前**：会在取消时掩盖 `PixelBudget`、`SurfaceBudget`、`WorkBudget` 或几何错误，破坏既有预算契约。只在预检（包括索引与全部预算计算）完成后、`View::trim`/`Surface::Target`/目标分配之前检查；因此预取消请求零观察事件、零目标分配，也不修改已有 `View`。
- **每个分块只检查一次且放在缓存命中之后**：缓存命中的复制仍会继续，取消后的循环不会立即停止；放在循环顶部可以统一在每块处理前退出。对未缓存分块再在 `Surface::Tile` 回调之后补查一次，避免回调触发取消后仍分配并栅格化该块。块内取消（其他线程）最多完成当前已开始的整块，下一块边界立即返回，已提交到 `View` 的整块保持一致。
- **无代次的 Session 或只返回一个错误码**：无法阻止调用方在创建新请求后继续用旧 `Ticket` 渲染或提交旧帧；如果旧 `Ticket` 进入 `View::render`，`trim` 可能按旧倍率清空新倍率分块。`Session` 持有活跃 `Generation`、活跃 `CancelToken` 与最近一次成功提交的 `ActiveFrame` 元数据；`next_ticket()` 先取消旧令牌、再推进单调代次并返回共享新令牌的 `Ticket`。`render`/`render_observed` 与 `commit` 都先校验代次与令牌，旧请求在接触 `View` 前就返回 `Error::Cancelled`。`begin()` 保留为 `next_ticket()` 的别名。
- **只比较代次和取消状态**无法区分两个会话各自签发的第 1 代票据。在 `f4f96f8` 上，用 A 的票在 B 绘制、用 B 的票提交 A 的帧、用 A 的票向 B 提交 B 的帧，三次调用均误返回成功。每次签发新票据都会创建独立的取消标志。检查票据和帧是否共享当前标志即可区分请求，无需新增全局编号。
- 在 `Session` 中保留活跃帧像素会影响 `Limits` 对工作内存的核算，并复制调用方已持有的目标像素。`ActiveFrame` 只保存代次与 `Request`。`Frame` 私有持有一份请求令牌的克隆，提交成功后像素仍归调用方所有。
- **取消后丢弃整个 View 或保留半成品**：取消不能回滚已经完整绘制并计入预算的同倍率分块。实现只在整块光栅化并复制成功后写入 `View`，失败或取消时当前尚未完成的分块被丢弃，已有条目保持原状且总字节数仍受剩余工作预算与容量上限约束。

确定性验证（`crates/render-cpu/tests/session.rs`，`cargo test --locked -p inkfacet-scene -p inkfacet-render-cpu`）：

| 场景 | 观测/测量 | 结果 |
| --- | --- | --- |
| 预取消（`CancelToken::cancel()` 后） | `Surface` 观察事件、目标分配、`View` 保留字节 | 0 事件；保留的 280 × 280 × 4 = 313,600 字节完全不变；返回 `Error::Cancelled`，`Display` 为 `render cancelled` |
| 1024 × 768 页面 1×（12 个网格单元）在第 1 个 `Surface::Tile` 回调内取消 | `Surface::Tile` 事件数、保留字节 | 恰好 1 个 `Target` 事件 + 1 个 `Tile` 事件；在分配该分块前返回 `Error::Cancelled`，保留 0 字节；随后完整重试观察到全部 12 个 `Tile`，像素与一次性整页渲染逐字节一致 |
| 同倍率已保留 4 块（1,364,224 字节）后，在下一请求的 `Surface::Target` 回调内取消 | 保留字节、事件、后续命中 | 保留的 4 块字节数不变且不超过 2 MiB 容量；无 `Tile` 事件；后续 768 × 768 请求只需 5 个新分块（9 格减去复用的 4 格），输出与一次性渲染逐字节一致 |
| `Session` 连续代次 `1× → 2× → 4×` 与快速平移 | 过期票渲染/提交、同倍率复用、平移复用、内存 | 每代 4 个分块；过期 `1×`/`2×` 票渲染返回 `Cancelled`、0 事件且不改变 `4×` 保留字节；同倍率同区域新票 0 个 `Tile` 事件；过期票提交返回 `Cancelled` 且活跃代次仍为上一次成功请求；平移 256 px 复用 2 块、新分配 2 块，像素等于整页渲染；保留字节始终 ≤ 2 MiB 容量且 ≤ 默认 128 MiB 工作预算 |
| 两个会话同为第 1 代，共享页面或使用不同页面，1.25× 和 2× | 交叉使用票和帧，随后尝试用外来票切换到 3× | 三种组合均返回 `Cancelled`。外来缩放请求产生 0 个 `Surface` 事件，保留字节和活跃帧元数据不变。合法克隆票重绘产生 0 个 `Tile` 事件，像素与直接绘制逐字节一致 |
| 克隆票在绘制后取消 | 本会话提交和重绘，另一会话独立提交 | 本会话均返回 `Cancelled`，另一会话仍能使用自己的克隆票提交 |
| 预算边界（256 × 256 视口、304 × 304 分块） | 精确边界与减 1 字节 | 目标 262,144 字节、分块上限 369,664 字节、工作峰值 631,808 字节；精确值通过，减 1 字节分别返回 `SurfaceBudget { requested: 369664, limit: 369663 }` 与 `WorkBudget { requested: 631808, limit: 631807 }`，均 0 个 `Surface` 事件、保留 0 字节 |

## Decision and consequences

`PreparedPage::run` 增加可选 `&CancelToken`：预检与预算通过后、`View::trim` 和 `Surface::Target` 之前检查一次；多块循环顶部检查一次；`Surface::Tile` 观察回调后、分配分块前再检查一次。取消统一返回 `Error::Cancelled`，当前未完成分块不写入 `View`。新增 `PreparedPage::render_with_cancel`、`View::render_with_cancel` / `render_observed_with_cancel` 与顶层 `render_observed_with_cancel`，旧接口传入 `None` 路径保持原行为和事件序列。

`crates/render-cpu/src/session.rs` 中的 `Session::new(page, limits, capacity)` 持有一份 `View`。`next_ticket()` / `begin()` 取消旧令牌、递增会话内的代次并创建新的 `CancelToken`。会话、票及对应帧通过克隆共享同一份 `Arc<AtomicBool>`。令牌内部用 `Arc::ptr_eq` 判断是否属于同一请求。只要还有票据或帧持有令牌，对应的取消标志就不会释放。

`Session::render` / `render_observed` 在接触 `View` 前检查票的代次、令牌身份与取消状态。`commit` 重新检查票，再核对帧的代次和令牌身份。过期、外来或已取消的请求均返回 `Error::Cancelled`，只有校验成功才能更新 `ActiveFrame`。`Session::retained_bytes()` 暴露当前保留字节，便于调用方核对容量与 `Limits`。

已知限制与取舍：

- 取消只能在预检后、分块边界和 `Surface::Tile` 分配前生效；单个分块内部（字形、路径、掩码或图片采样）不会中途打断，其他线程触发取消时最多完成当前开始的整块。直接绘制的小页在进入网格循环时也会检查取消状态，但不会触发 `Surface::Tile` 回调。
- 会话仍是单线程同步 API（`&mut self` 串行化渲染），不提供线程池、异步调度或 UI 事件循环；`CancelToken` 可克隆到其他线程只用于触发取消。`Frame` 的像素归调用方，`ActiveFrame` 只记录代次与请求元数据，不保存像素。
- 取消节省的是未开始的后续分块工作，不改变已完成像素，也不放宽任何误差或预算门槛；本次未记录壁钟加速比，证据是确定性的观察事件数、保留字节数和像素逐字节一致。
- 代次是 `u64` 单调递增，未实现溢出回绕；实际上不会在单个会话内达到上限。`Ticket::cancel()` 会取消当前代次，使该票自身也无法再渲染或提交。

回退路径：移除 `session.rs` 与相应导出、把 `run` 的可选令牌参数恢复为 `None` 路径并撤回新增测试与文档即可；无数据格式或持久化迁移。若后续需要更细粒度取消（分块内中断）、异步工作池、跨 `PreparedPage` 会话复用或可观测的同倍率字形缓存命中计数，应在本决策基础上单独评估并记录新的测量。