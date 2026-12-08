# 0154: Send+Clone 实时引擎、在形成 K 线预览与 153/153 全指标流式覆盖

## 背景

在 T1 完成零中间分配批处理（`OhlcvView` / `AlignedFrame` / 153/153 `run_in_place`）之后，`tulipindicators` 在实时增量路径上还存在四个阻碍 `alpha2` 和 `tradeblazer` 深度集成的结构性缺口：

1. `IndicatorStream` 既不是 `Send` 也不是 `Clone`，无法放进 `alpha2` 多线程 `SharedComputeHub`（`Mutex`/`RwLock`），也无法在实时 tick 更新当前未收盘 K 线（forming bar）时克隆状态做零漂移试算。
2. 仍有 15 个指标（6 个 Hilbert Transform、`imi`、`beta`、`correl`、`alma`、`t3`、`sarext`、`ma`、`mavp`、`macdext`）没有实现 `create_stream`，旧 `DynamicIndicatorState` 只能退化到 $O(N^2)$ 全量重算的 `BatchState`。
3. 旧 `DynamicIndicatorState::update` 每来一根 K 线会分配多个 `Vec`，且不支持“历史单遍 seed + 已收盘 commit + 未收盘 preview”以及两级嵌套指标实时计算（如 `SMA(RSI(14), 5)`）。

## 主要目标

- 将 `IndicatorStream` 升级为 `Send + Clone`（通过对象安全的 `IndicatorStreamClone` 与 `impl Clone for Box<dyn IndicatorStream>`），并提供零堆分配单步入口 `IndicatorStream::step`。
- 补齐最后 15 个缺失指标的原生增量流，实现注册表 153/153 指标 100% 原生流式覆盖，彻底消除 $O(N^2)$ `BatchState` 回退。
- 新增 `RealtimeEngine` 与 `ChainedRealtime`（`rust/src/realtime.rs`），支持单遍历史 `seed_ohlcv`/`seed_series`/`seed_inputs`、零分配 `commit_bar`、零漂移 `preview_bar` 和两级指标链式实时预览/提交。
- 移除旧 `DynamicIndicatorState` / `IndicatorStateFactory` 过渡壳，保留 14 个强类型 `IndicatorState`（`RsiState`/`MacdState` 等）不受破坏。

## 改动概览

- `rust/src/core/types.rs`、`rust/src/core/indicator.rs`：新增 `MAX_INDICATOR_OUTPUTS = 4`、`IndicatorStreamClone`、`impl Clone for Box<dyn IndicatorStream>`，要求 `IndicatorStream: IndicatorStreamClone + Send`，增加栈切片零分配 `step(&mut self, inputs, out) -> Result<bool, IndicatorError>`。
- `rust/src/indicators/**`：为全部既有 107 个 `*Stream`（及 `MonotonicQueue`、`LagRing`、`RegressionProjection`）补充 `Clone`；为最后 15 个指标实现流式内核：
  - `imi.rs`（`ImiStream`）
  - `math/correlation.rs`（`BetaStream`、`CorrelStream`）
  - `overlay/beta_smoothers.rs`（`AlmaStream`）
  - `overlay/t3.rs`（`T3Stream` 六级 EMA 级联状态机）
  - `indicator/sarext.rs`（`SarextStream`）
  - `overlay/talib_ma.rs`（`MaStream`、`MavpStream`、`create_ma_stream`）
  - `indicator/macdext.rs`（`MacdExtStream`）
  - `indicator/ht.rs`（`ShortHtStream`、`LongHtStream`、`HtTrendlineStream`、`StreamingPriceWma`，全部固定栈环形缓冲）
- `rust/src/realtime.rs`：新增 `RealtimeEngine` 与 `ChainedRealtime`，统一历史单遍 seeding（自动兼容所有旧 stream 的缓冲区长度检查）、收盘提交与未收盘预览。
- `rust/src/state.rs`、`rust/src/lib.rs`、`examples/realtime_preview.rs`、`rust/tests/realtime_api.rs`、`rust/tests/state_api.rs`、`rust/tests/documentation_style.rs`：清理旧 `DynamicIndicatorState`/`IndicatorStateFactory` 与 `examples/dynamic_state.rs`，新增 153/153 全量流式等价性与零漂移预览回归测试。

## 关键知识

1. **对象安全克隆（`IndicatorStreamClone`）**：Rust 的 `Clone` 因为返回 `Self` 不是对象安全的 trait。通过定义一个只返回 `Box<dyn IndicatorStream>` 的辅助 trait `IndicatorStreamClone` 并为所有 `T: 'static + IndicatorStream + Clone` 提供 blanket impl，再为 `Box<dyn IndicatorStream>` 实现 `Clone`，就能让任意动态指标状态以极低成本快照克隆。
2. **形成 K 线预览（forming-bar preview）零漂移原理**：期货盘中 1 分钟或 15 分钟 K 线在未收盘前每秒可能收到数十笔 tick，OHLCV 不断抖动。把已收盘的 `n-1` 根 K 线提交进 `RealtimeEngine`，每笔盘中 tick 只调用 `preview_bar(forming_bar, &mut out)`（克隆流做单步试算后丢弃），既满足 $O(1)$ 延迟，又保证收盘前无论价格怎么剧烈跳动都不会污染递归指标（EMA/RSI/MACD/KDJ/PSAR/HT）的长期状态。
3. **单遍历史 Seeding 零额外分配技巧**：`seed_inputs` 直接复用最终 `AlignedFrame` 列的 `Vec<Real>` 传给 `feed_in_place`，写入完毕后再用 `copy_within(0..written, warmup)` 原地右移并填充头部 `Real::NAN`。这样无需额外临时 buffer，也同时兼容历史上部分 `feed_in_place` 校验 `outputs[i].len() >= input.len()` 的实现。

## 补充知识

1. **用 `Ring` 把递归算法从随机访问改写为常数内存流式算法**：TA-Lib 的 `ht_*`（Hilbert Transform）批处理代码表面上访问了 `input[today - 3]` 和 `prefix_sum[end] - prefix_sum[start]`，容易误以为需要保存完整历史数组。但检查上界可以发现滞后最多 3 根、周期被 `clamp(6.0, 50.0)` 封顶在 50 以内，因此只需 `[Real; 3]` 和 `[Real; 52]` 两个栈数组就能实现 bit-identical 的 $O(1)$ 内存流式执行。
2. **在 Rust workspace 跨仓演进时先稳住库内全量门禁再切消费方**：本提交移除了过渡壳 `DynamicIndicatorState`，但所有改动严格限定在 `tulipindicators` 内部并通过 `make rust-check` 和 `-D warnings` 校验；下一步完成 T3 共享核后，再在 T4 一次性把 `alpha2` 与 `tradeblazer` 切到新 API。

## 验证

- `cd /Users/dev/workspace2/hc_apps/tulipindicators && cargo fmt --all --check`：通过。
- `cd /Users/dev/workspace2/hc_apps/tulipindicators && make rust-check`：全部集成测试通过（含 `realtime_api` 153/153 全指标流式校验、短种子预热校验、14 类代表指标 10 次剧烈 tick 预览零漂移校验、`ChainedRealtime` 嵌套校验、TA-Lib 9 种 MA/`mavp`/`macdext`/`sarext` 全模式校验、C 数值黄金对账、TA-Lib 对账、K 线形态对账及全部 doc-tests）。
- `cd /Users/dev/workspace2/hc_apps/tulipindicators && cargo clippy --all-targets --all-features -- -D warnings`：0 warnings。
- `git diff --check`：通过。

## 未覆盖项

- 公共低层原语核（`kernels`：`EmaKernel`/`CnSmaKernel`/`WildersKernel`/`RollingMinMaxKernel`/`RollingStdDevKernel`/`EwmaVolKernel`）与 `run_candles_ohlcv` 将在 T3 提交中实现。
- `alpha2`（`alpha-market` / `SharedComputeHub` / `alpha-research`）与 `tradeblazer` 消费方迁移将在 T4 完成。
