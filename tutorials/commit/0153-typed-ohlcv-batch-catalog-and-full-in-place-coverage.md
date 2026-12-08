# 0153 — 面向 alpha2 定制的强类型 OHLCV 批算接口、完整元数据目录与全量 `run_in_place` 收口（Slice T1）

## 背景

`tulipindicators` 早期 Rust 端口沿袭了原版 C API 的无类型 `&[&[Real]]` 输入与短输出数组风格，随后为了适配 `alpha2` 又叠了 `frame.rs`、`frame_state.rs`、`ndarray_api.rs` 等过渡封装。在实际业务（主观技术分析看盘、策略回测、指标嵌套）中，这暴露出四类摩擦：

1. 调用方每次都要自己把 `OhlcvSeriesView` 按 `input_names` 字符串映射拼装成 `Vec<&[Real]>`；
2. `run_aligned` 绕过 `run_in_place`，先分配短输出 `Vec<Vec<Real>>`，再分配 `values: Vec<f64>` + `valid: Vec<bool>` 做二次拷贝；
3. 还有 30 个指标（包括 `dc`、`kc`、`psar`、`vwap`、`vwma`、`cmf`、`fi`、`sum`、`max`、`min` 等高频常用指标）未重写 `run_in_place`，默默走默认分配路径；
4. `IndicatorMetadata` 缺少参数默认值、类型上下界与绘图形态提示，导致前端和测试各自硬编码多份参数表。

## 主要目标

1. 引入强类型行情与规格类型（`OhlcvView`、`OhlcvBuf`、`BarSample`、`InputSlot`、`ParamSpec`、`OutputSpec`、`OutputPlotKind`），并增加可选 `serde` feature 直接服务 `alpha2` 目录导出。
2. 用全新的零中间分配 `NaN` 行对齐批算模块（`batch.rs`）替代旧的 `frame.rs` / `frame_state.rs` / `ndarray_api.rs`，原生支持前导 `NaN` 指标嵌套（`eval_series`、`eval_nested_ohlcv`）和可复用缓冲区 `IndicatorWorkspace`。
3. 补齐全部剩余 30 个指标的 `run_in_place`（实现 153/153 全覆盖），保留 `c/tests/*.txt` 全部黄金数值验证不变。

## 改动概览

- **核心类型与目录**（[types.rs](file:///Users/dev/workspace2/hc_apps/tulipindicators/rust/src/core/types.rs)、[error.rs](file:///Users/dev/workspace2/hc_apps/tulipindicators/rust/src/core/error.rs)、[indicator.rs](file:///Users/dev/workspace2/hc_apps/tulipindicators/rust/src/core/indicator.rs)、[catalog.rs](file:///Users/dev/workspace2/hc_apps/tulipindicators/rust/src/catalog.rs)）：
  - 新增 `OhlcvView`（支持栈上零分配 `bind_slots`）、`OhlcvBuf`、`BarSample`、`InputSlot`、`ParamKind`/`ParamSpec`、`OutputPlotKind`/`OutputSpec` 与 `IndicatorDescriptor`；
  - 为全部 153 个指标建立经单元测试穷举校验的默认参数、参数边界与绘图形态表，移除 `golden_indicators.rs` 中的手工 `default_options` 匹配；
  - 新增 `UnsupportedInputSlot` 与 `NotSingleSeries` 两个显式错误变体。
- **零中间分配批算层**（[batch.rs](file:///Users/dev/workspace2/hc_apps/tulipindicators/rust/src/batch.rs)）：
  - 实现 `eval_into` / `eval_ohlcv_into` / `eval_ohlcv` / `eval_series_into` / `eval_series` / `eval_nested_ohlcv` 与 `IndicatorWorkspace`；
  - 输出列直接分配 `vec![Real::NAN; n]` 并把 `run_in_place` 写进 `&mut col[lookback..n]`，彻底消除短输出中间数组和 `Vec<bool>` 掩码分配；
  - `eval_series` 自动跳过前导 `NaN` 预热段并在无内部空洞时零拷贝直接喂给 `eval_into`，`eval_nested_ohlcv` 自动继承上游 `is_overlay`。
- **全量 `run_in_place` 补齐与旧过渡层清理**：
  - 为 `psar`、`msw`、`max`/`min`/`maxindex`/`minindex`、`sum`、`trima`、`vwma`、`tsi`、`posc`/`rvi`/`smi`、`copp`/`kst`/`pfe`/`rmi`、`cmf`/`fi`、`abands`/`dc`/`kc`/`ce`/`pbands`/`pc`/`vwap`、`alma`/`ikhts`/`rmta`/`mama` 共 30 个指标补齐真零中间分配 `run_in_place`（并修正 `tsi`/`fi`/`kc`/`mama` 的 `lookback` 参数校验）；
  - 移除项目不再使用的 `frame.rs`、`frame_state.rs`、`ndarray_api.rs` 及其测试与示例，移除 `ndarray` 依赖，新增可选 `serde` feature；
  - 新增 [batch_api.rs](file:///Users/dev/workspace2/hc_apps/tulipindicators/rust/tests/batch_api.rs) 穷举验证全部 153 个指标的 catalog 规格、默认参数、`OhlcvView` 绑定、套指标继承与 `IndicatorWorkspace` 复用一致性。

## 关键知识

1. **为什么用 `f64::NAN` 代替 `(Vec<f64>, Vec<bool>)` 做行对齐？**
   - `f64::NAN` 与有效值共用同一连续缓存行，省去第二份 `Vec<bool>` 内存与双指针同步；
   - 批算可以直接在目标切片的尾部子切片 `&mut out[lookback..n]` 上就地执行 `run_in_place`，把 3 次分配 + 2 次拷贝压成 **1 次分配 + 0 次额外拷贝**；
   - 到 IPC/JSON 边界再按需 `.to_options()` 或序列化 `NaN -> null`，内部回测与嵌套指标全程直接吃 `&[Real]`。
2. **为什么要在 `IndicatorMetadata` 外单独做穷举校验的 `catalog.rs`？**
   - 130+ 个指标源文件各自维护的静态 `METADATA` 只需保留最小核心字段，而 `catalog.rs` 集中管理默认参数、参数范围和画图提示，并由 `all_153_indicators_have_exact_catalog_specs_and_valid_defaults` 强制检查每个指标的 `param_specs` 名称、数量与 `lookback` 合法性，防止新增指标漏配。

## 验证

- `cd /Users/dev/workspace2/hc_apps/tulipindicators && make rust-check`：
  - `cargo fmt --all --check`：PASS
  - `cargo test`（含 `batch_api` 4/4、`china_futures_indicators`、`golden_indicators`、`stable_parity`、`beta_parity`、`talib_missing_parity`、`state_api`、`candles_parity`、`documentation_style`、`run_single_style` 与 doc-tests）：全部 PASS
  - `cargo clippy --all-targets --all-features`（含 `--features serde`）：PASS（0 warnings）
- Python 静态审计全部 131 个 `impl Indicator`：`Missing run_in_place: []`（100% 覆盖）。

## 未覆盖项

- 实时流式层（`Send` 约束、零分配 `commit_bar` / 未收盘 Forming Bar `preview_bar`、补齐剩余 14 个缺失流式实现的指标）将在下一提交 Slice T2 完成。
- 面向 `alpha-research` 与 `tradeblazer` 的共享底层零分配原语核（`EmaKernel`、`CnSmaKernel`、`RollingMinMaxKernel`、`RollingStdDevKernel`、`EwmaVolKernel`）与 `candles::run_candles_ohlcv` 将在 Slice T3 完成。
- `alpha2` 与 `tradeblazer` 消费端迁移将在 Slice T4 同步更新（本提交改变了 `tulipindicators` 公开 API，移除了 `run_aligned_by_name` 等旧符号）。
