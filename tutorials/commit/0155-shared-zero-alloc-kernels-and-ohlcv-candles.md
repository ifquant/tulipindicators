# 0155: 共享零分配低层核（kernels）与 OhlcvView K 线形态入口

## 背景

`alpha2`（CTA 回测管道 `alpha-research::cta`、实盘规则 `alpha-research::live_rules`）和 `tradeblazer` 解释器中长期散落着多份手写的底层数学循环：标准 EMA、中国期货三参递归 `SMA(X, N, M)`、Wilder 平滑、Donchian $O(N \cdot L)$ 滑动极值、样本标准差与 Carver EWMA 价格波动率。这些实现虽然算法简单，但分散维护容易引入批处理/实盘公式漂移、重复写 `O(N*L)` 扫描，也不符合“技术分析算法统一归口 `tulipindicators`”的仓库边界。

同时，K 线形态识别入口 `candles::run_candles` 仍要求调用方手动组装 4 元裸切片 `&[open, high, low, close]`，与 T1 建立的强类型 `OhlcvView` 契约不统一。

## 主要目标

- 在 `tulipindicators` 新增 `kernels` 模块（`Send + Clone`，稳态零堆分配），将上述 6 类高频底层原语沉淀为统一可复用内核，全部支持非破坏性 `preview`：
  - `EmaKernel`（含 `replace_last` 支撑在形成 K 线覆盖）
  - `CnSmaKernel`（中国期货/文华/TB 三参递归 SMA，含 `with_seed` 适配 KDJ 初值 `50.0`）
  - `WildersKernel`（Wilder `1/n` 递归平滑）
  - `RollingMinMaxKernel`（$O(1)$ 均摊单调队列，支持全窗口与部分窗口 Donchian 模式及零克隆 $O(1)$ `preview`）
  - `RollingStdDevKernel` & `slice_stddev`（两遍数值稳定方差，支持 `ddof = 0` 总体标准差与 `ddof = 1` 样本标准差）
  - `EwmaVolKernel`（Carver EWMA 价格变动波动率，提供固定初值下限与动态下限两种模式）
- 在 `candles` 模块新增 `run_candles_ohlcv(&OhlcvView, CandleSet, &CandleConfig)` 并从 crate 根重导出。

## 改动概览

- `rust/src/kernels.rs`：实现 6 个零分配核心结构及 `slice_stddev`，提供完整 rustdoc。
- `rust/src/candles.rs`：新增 `run_candles_ohlcv`。
- `rust/src/lib.rs`、`Cargo.toml`、`rust/tests/documentation_style.rs`：导出 `kernels` 与 `run_candles_ohlcv`，登记 `kernels_api` 集成测试和文档风格检查。
- `rust/tests/kernels_api.rs`：覆盖全部 6 个内核的 `Send + Clone` 约束、位级等价性、零漂移 `preview`、`replace_last`、`ddof=0/1`、`O(N)` Donchian 与 `run_candles_ohlcv` 等价性验证。

## 关键知识

1. **避免浮点融合顺序引发的跨仓位级漂移**：`EmaKernel` 与 `CnSmaKernel` 刻意保留了 `alpha * x + (1.0 - alpha) * cur` 与 `(m * x + (n - m) * cur) / n` 的精确 IEEE-754 运算顺序（而不擅自改成 FMA），确保 `tradeblazer` 和 `alpha-research` 替换手写循环后，对 85,500+ 历史输出值仍保持 0 bit 偏差。
2. **零克隆 $O(1)$ 单调队列预览**：`RollingMinMaxKernel::preview_partial` 直接检查队头未过期元素并与当前试算值取 `min`/`max`，完全不克隆 `VecDeque`，在高频盘中 tick 试算通道突破时保持纯寄存器开销。
3. **两遍法防止高价期货合约的方差抵消**：中国股指期货或黄金合约价格量级在 3,500–6,000 以上，`sum(x^2)/n - mean^2` 单遍公式容易因大数相减发生灾难性精度损失；`RollingStdDevKernel` 与 `slice_stddev` 采用两遍 `(x - mean)^2` 求和，兼具 `ddof = 0/1` 灵活性与数值稳定性。

## 补充知识

1. **为什么把 `kernels` 放在 `tulipindicators` 而不是 `alpha-research`**：按兄弟项目边界约定，任何通用数学/技术分析原语放进 `tulipindicators` 后，`alpha2` 和 `tradeblazer` 可以直接共享单一真源，不再在两个独立仓库里各自维护近似公式。
2. **`Copy` 内核与 `replace_last` 语义**：`EmaKernel`、`CnSmaKernel`、`WildersKernel`、`EwmaVolKernel` 全是纯栈 `Copy` 类型（几十字节），放入 `HashMap` 缓存几乎无额外开销；`replace_last` 保留前一根收盘态 `prev`，正好匹配 `tradeblazer` 同一 K 线上多次覆写收盘价的缓存命中路径。

## 验证

- `cd /Users/dev/workspace2/hc_apps/tulipindicators && cargo fmt --all --check`：通过。
- `cd /Users/dev/workspace2/hc_apps/tulipindicators && make rust-check`：全部集成测试（含新增 `kernels_api` 8 项测试与全量 C/beta/TA-Lib/candle/realtime 测试）及 doc-tests 全部通过。
- `cd /Users/dev/workspace2/hc_apps/tulipindicators && cargo clippy --all-targets --all-features -- -D warnings`：0 warnings。
- `git diff --check`：通过。

## 未覆盖项

- `alpha2` 与 `tradeblazer` 消费方替换到新批处理/实时/内核 API 将在下一切片（T4）完成并执行全仓端到端回归。
