# 0152：新增中国期货经典技术指标 `kdj` / `bias` / `bbi` / `ene` / `tower`（batch / in-place / stream 全对齐）

## 背景

在对接中国期货主观技术分析工作台（如 `alpha2`）时，现有 Tulip 稳定/beta 指标库虽已涵盖欧美经典指标（`sma`、`ema`、`bbands`、`kc`、`dc`、`macd`、`rsi`、`stoch` 等），但在国内期货盘面（文华财经 / 通达信 / 博易大师 / TradeBlazer）中还有五类极高频使用的本土标准指标缺失或口径不同：

1. **中国版 `kdj`**：与欧美简单移动平均版 `stoch` 不同，国内标准 `KDJ(9,3,3)` 对 `RSV` 使用 `SMA(x, m, 1)` 指数递归平滑（初值 `50.0`），并直接输出 `kdj_k`、`kdj_d` 与 `kdj_j = 3K - 2D`。
2. **`bias`（乖离率）**：衡量当前收盘价相对 `SMA(n)` 的百分比偏离 `(close - ma) / ma * 100`。
3. **`bbi`（多空指数）**：四周期均线均值 `(SMA(3) + SMA(6) + SMA(12) + SMA(24)) / 4`，常作为国内期货主图多空分水岭。
4. **`ene`（轨道线）**：非对称百分比包络通道 `UPPER = (1 + m1%) * MA(n)`、`LOWER = (1 - m2%) * MA(n)`、`MID = (UPPER + LOWER) / 2`。
5. **`tower`（宝塔线）**：经典价格反转趋势线，在多头态下仅当收盘跌破前 `N` 根最低收盘价才翻空，空头态下仅当收盘突破前 `N` 根最高收盘价才翻多。

遵循库边界约束，指标算法与高性能内核统一收口在 `tulipindicators`，不在下游应用 UI 中临时手写重复公式。

## 主要目标

- 在 `rust/src/indicators/` 新增 `kdj`、`bias`、`bbi`、`ene`、`tower` 五个 Rust 指标，并注册到 `registry::all()`、`registry::find()` 与 crate 顶层导出。
- 严格遵循本仓库指标收口模板：每个指标均提供 `run()`、`run_in_place()`、`create_stream()` 与专用单遍 `run_<indicator>_batch(...)` 内核，避免热路径多余堆分配。
- 保证 `tower` 输出全部位于价格量纲（`tower_line` 与 `tower_pivot`），且满足 `bullish <=> tower_line >= tower_pivot`，可直接叠加到主图价格坐标轴而不拉歪纵轴比例。

## 改动概览

- `rust/src/indicators/indicator/kdj.rs`：实现中国标准 `Kdj`（`period, k_smooth, d_smooth`），热循环采用滚动极值与 `mul_add` 递推，输出 `kdj_k` / `kdj_d` / `kdj_j`。
- `rust/src/indicators/indicator/bias.rs`：实现 `Bias`（`period`），单遍滑窗求和并保护 `ma == 0` 除零边界。
- `rust/src/indicators/overlay/bbi.rs`：实现 `Bbi`（`period1..period4`），单遍维护 4 组滚动和，零中间 `Vec` 分配。
- `rust/src/indicators/overlay/ene.rs`：实现 `Ene`（`period, upper_pct, lower_pct`），按通道惯例依次输出 `ene_lower` / `ene_middle` / `ene_upper`，严格校验 `lower_pct in [0, 100)`。
- `rust/src/indicators/overlay/tower.rs`：实现 `Tower`（`reversal_bars`），使用 `MonotonicQueue` 在 `O(N)` 时间内维护前 `N` 根收盘高低点并输出价格量纲的 `tower_line` 与 `tower_pivot`。
- `rust/src/registry.rs`、`rust/src/lib.rs`、`rust/src/indicators/{indicator,overlay}/mod.rs`：完成 5 个指标的注册（`registry::all()` 增至 153 项）与公开导出。
- `rust/tests/china_futures_indicators.rs` & `rust/tests/golden_indicators.rs`：补充数学公式精确验算、`run == run_in_place == chunked stream == run_aligned_by_name` 测试以及全量注册表流式对拍默认参数。

## 关键知识

1. **为什么 `kdj` 需要独立实现，而不是直接复用 `stoch`？**
   - `stoch` 对快线 K 和慢线 D 采用等权简单移动平均（`RingSum / m`），且 lookback 为 `k_period + k_slow + d_period - 3`；而中国期货/股票软件通用 `KDJ(9,3,3)` 在第 `period - 1` 根即开始输出，并用 `K_t = (m1-1)/m1 * K_{t-1} + 1/m1 * RSV_t`（初值 `50`）递推平滑，两者在趋势初期和拐点数值差异显著。
2. **为什么主图 `Overlay` 指标不能混入 `+1/-1` 趋势标志列？**
   - 像 `alpha2` 这类图表宿主会把 `IndicatorCategory::Overlay` 的全部输出列绘制在价格主轴上。如果 `tower` 直接输出 `+1/-1` 标志列，主图价格轴会被压缩到 `[-1, 3500]`。改为输出 `tower_line`（收盘轨迹）与 `tower_pivot`（多头取前 N 根低点支撑、空头取前 N 根高点阻力），既全为价格量纲，又天然保持多头 `line >= pivot`、空头 `line <= pivot` 的单调语义。

## 验证

- `make rust-check`（含 `cargo fmt --all --check`、`cargo test` 全量测试含 `golden_indicators` / `documentation_style` / `run_single_style` / `china_futures_indicators`、`cargo clippy --all-targets --all-features`）：PASS。
- `git diff --check`：PASS。

## 未覆盖项

- 本次仅新增 Rust crate 侧实现，未修改 `c/` 目录的 C99 源码、`indicators.h` 或 `c/tiamalgamation.c`，C API 与分发产物兼容性不受影响。
- 尚未为这 5 个新增指标补充独立的 `Typed IndicatorState`（如 `KdjState`）封装；增量调用方可通过 `Indicator::create_stream` 或 `DynamicIndicatorState::from_name` / `DynamicIndicatorFrameState` 消费。
