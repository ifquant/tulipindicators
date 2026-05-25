# Ndarray Indicator Frame Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [x]`) syntax for tracking.

**Goal:** Make `tulipindicators` serve alpha2's long-term data flow by exposing ndarray-friendly, row-aligned technical-indicator frames while preserving the existing slice-first hot kernels.

**Architecture:** Keep existing `Indicator`, `IndicatorStream`, and `DynamicIndicatorState` as the internal execution contracts because they are already efficient, tested, and registry-backed. Add a public frame layer that converts Tulip's short outputs into input-length-aligned columns with explicit validity masks, then add an optional `ndarray` feature that accepts `ArrayView1<Real>` without forcing every indicator implementation to be rewritten around ndarray. Add a realtime state wrapper that emits row-indexed `IndicatorUpdate` values so alpha2 can feed chart, stats, and strategy consumers from the same stream.

**Tech Stack:** Rust 2021, existing `tulipindicators` crate, optional `ndarray = "0.16"` feature, existing registry and state APIs, Cargo integration tests.

---

## Current Facts

- Repo root: `/Users/dev/workspace2/hc_apps/tulipindicators`.
- Current crate root is `/Users/dev/workspace2/hc_apps/tulipindicators/Cargo.toml`; there is no `rust/Cargo.toml` in the current checkout.
- Existing public Rust layers:
  - batch: `Indicator::run`, `Indicator::run_single`, `Indicator::run_in_place`
  - stream: `IndicatorStream`
  - bounded state: `IndicatorState`, `DynamicIndicatorState`
- Existing batch outputs are Tulip-style short series: output length is `input_len - lookback`.
- Alpha2's long-term consumer shape needs row-aligned outputs:
  - chart wants full history plus latest append/update
  - stats wants vectors/matrices with a validity mask
  - strategy wants latest value and historical windows
- This plan does not add alpha2 integration code yet. It makes `tulipindicators` expose the stable public API that alpha2 should consume in a follow-up plan.

## File Map

- Modify: `/Users/dev/workspace2/hc_apps/tulipindicators/Cargo.toml`
  - Add optional `ndarray` dependency and feature.
  - Add new integration tests.
- Create: `/Users/dev/workspace2/hc_apps/tulipindicators/rust/src/frame.rs`
  - Own row-aligned batch output types and slice-first aligned runners.
- Create: `/Users/dev/workspace2/hc_apps/tulipindicators/rust/src/ndarray_api.rs`
  - Own optional ndarray input conversion and ndarray public runners.
- Create: `/Users/dev/workspace2/hc_apps/tulipindicators/rust/src/frame_state.rs`
  - Own realtime row-aligned update wrapper around `DynamicIndicatorState`.
- Modify: `/Users/dev/workspace2/hc_apps/tulipindicators/rust/src/lib.rs`
  - Export the new frame APIs and gate ndarray APIs with `#[cfg(feature = "ndarray")]`.
- Create: `/Users/dev/workspace2/hc_apps/tulipindicators/rust/tests/indicator_frame.rs`
  - Test row-aligned frame semantics with single-output and multi-output indicators.
- Create: `/Users/dev/workspace2/hc_apps/tulipindicators/rust/tests/ndarray_api.rs`
  - Test ndarray view conversion, non-contiguous copy fallback, and parity with slice APIs.
- Create: `/Users/dev/workspace2/hc_apps/tulipindicators/rust/tests/frame_state.rs`
  - Test realtime row-indexed updates and seeded frame parity.
- Create: `/Users/dev/workspace2/hc_apps/tulipindicators/examples/ndarray_indicator_frame.rs`
  - Show alpha2-style batch usage over ndarray arrays.
- Modify: `/Users/dev/workspace2/hc_apps/tulipindicators/README.md`
  - Add a short pointer to row-aligned frame and ndarray APIs.
- Create: `/Users/dev/workspace2/hc_apps/tulipindicators/tutorials/indicator-frame-api.md`
  - Explain batch frame, ndarray adapter, realtime updates, and alpha2 data-flow intent.
- Create: `/Users/dev/workspace2/hc_apps/tulipindicators/tutorials/commit/0151-add-row-aligned-indicator-frame.md`
  - Required commit tutorial if this plan is implemented as one commit. If execution splits this into multiple commits, allocate the next available tutorial number per commit.

## Design Contract

### Public Batch Types

Add these types in `/Users/dev/workspace2/hc_apps/tulipindicators/rust/src/frame.rs`:

```rust
use crate::core::error::IndicatorError;
use crate::core::indicator::{validate_computed_outputs, Indicator, IndicatorMetadata};
use crate::core::types::Real;
use crate::registry;

#[derive(Debug, Clone, PartialEq)]
pub struct IndicatorColumn {
    pub name: &'static str,
    pub values: Vec<Real>,
    pub valid: Vec<bool>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct IndicatorFrame {
    pub indicator: &'static str,
    pub input_len: usize,
    pub lookback: usize,
    pub columns: Vec<IndicatorColumn>,
}

impl IndicatorFrame {
    pub fn from_short_outputs(
        metadata: &'static IndicatorMetadata,
        input_len: usize,
        lookback: usize,
        outputs: Vec<Vec<Real>>,
    ) -> Result<Self, IndicatorError> {
        validate_computed_outputs(metadata, &outputs)?;
        let output_len = input_len.saturating_sub(lookback);
        for output in &outputs {
            if output.len() != output_len {
                return Err(IndicatorError::InternalInvariant {
                    indicator: metadata.name,
                    reason: "aligned frame output length did not match input_len - lookback",
                });
            }
        }

        let columns = metadata
            .output_names
            .iter()
            .copied()
            .zip(outputs)
            .map(|(name, short)| {
                let mut values = vec![0.0; input_len];
                let mut valid = vec![false; input_len];
                for (short_index, value) in short.into_iter().enumerate() {
                    let row_index = lookback + short_index;
                    values[row_index] = value;
                    valid[row_index] = true;
                }
                IndicatorColumn { name, values, valid }
            })
            .collect();

        Ok(Self {
            indicator: metadata.name,
            input_len,
            lookback,
            columns,
        })
    }

    pub fn column(&self, name: &str) -> Option<&IndicatorColumn> {
        self.columns.iter().find(|column| column.name == name)
    }
}

pub fn run_aligned(
    indicator: &'static dyn Indicator,
    inputs: &[&[Real]],
    options: &[Real],
) -> Result<IndicatorFrame, IndicatorError> {
    let metadata = indicator.metadata();
    let input_len = validate_aligned_input_len(metadata, inputs)?;
    let lookback = indicator.lookback(options)?;
    let outputs = indicator.run(inputs, options)?;
    IndicatorFrame::from_short_outputs(metadata, input_len, lookback, outputs)
}

pub fn run_aligned_by_name(
    name: &str,
    inputs: &[&[Real]],
    options: &[Real],
) -> Result<IndicatorFrame, IndicatorError> {
    let indicator = registry::find(name).ok_or_else(|| IndicatorError::UnknownIndicator {
        name: name.to_string(),
    })?;
    run_aligned(indicator, inputs, options)
}

pub(crate) fn validate_aligned_input_len(
    metadata: &IndicatorMetadata,
    inputs: &[&[Real]],
) -> Result<usize, IndicatorError> {
    if inputs.len() != metadata.input_names.len() {
        return Err(IndicatorError::WrongInputCount {
            indicator: metadata.name,
            expected: metadata.input_names.len(),
            actual: inputs.len(),
        });
    }

    let Some(first) = inputs.first() else {
        return Ok(0);
    };
    let expected = first.len();
    for (input_index, input) in inputs.iter().enumerate().skip(1) {
        if input.len() != expected {
            return Err(IndicatorError::InputLengthMismatch {
                indicator: metadata.name,
                expected,
                actual: input.len(),
                input_index,
            });
        }
    }
    Ok(expected)
}
```

### Optional Ndarray Types

Add these functions in `/Users/dev/workspace2/hc_apps/tulipindicators/rust/src/ndarray_api.rs`:

```rust
use crate::core::error::IndicatorError;
use crate::core::indicator::Indicator;
use crate::core::types::Real;
use crate::frame::{run_aligned, run_aligned_by_name, IndicatorFrame};
use ndarray::ArrayView1;
use std::borrow::Cow;

pub fn run_aligned_ndarray(
    indicator: &'static dyn Indicator,
    inputs: &[ArrayView1<'_, Real>],
    options: &[Real],
) -> Result<IndicatorFrame, IndicatorError> {
    let storage = inputs
        .iter()
        .map(contiguous_or_owned)
        .collect::<Vec<Cow<'_, [Real]>>>();
    let slices = storage.iter().map(|values| values.as_ref()).collect::<Vec<_>>();
    run_aligned(indicator, &slices, options)
}

pub fn run_aligned_ndarray_by_name(
    name: &str,
    inputs: &[ArrayView1<'_, Real>],
    options: &[Real],
) -> Result<IndicatorFrame, IndicatorError> {
    let storage = inputs
        .iter()
        .map(contiguous_or_owned)
        .collect::<Vec<Cow<'_, [Real]>>>();
    let slices = storage.iter().map(|values| values.as_ref()).collect::<Vec<_>>();
    run_aligned_by_name(name, &slices, options)
}

fn contiguous_or_owned(input: &ArrayView1<'_, Real>) -> Cow<'_, [Real]> {
    match input.as_slice() {
        Some(slice) => Cow::Borrowed(slice),
        None => Cow::Owned(input.iter().copied().collect()),
    }
}
```

### Realtime Update Types

Add these types in `/Users/dev/workspace2/hc_apps/tulipindicators/rust/src/frame_state.rs`:

```rust
use crate::core::error::IndicatorError;
use crate::core::types::Real;
use crate::frame::{run_aligned, IndicatorFrame};
use crate::state::DynamicIndicatorState;
use crate::{registry, Indicator};

#[derive(Debug, Clone, PartialEq)]
pub struct IndicatorUpdate {
    pub row_index: usize,
    pub values: Vec<Real>,
    pub valid: bool,
}

pub struct DynamicIndicatorFrameState {
    indicator: &'static dyn Indicator,
    options: Vec<Real>,
    row_count: usize,
    state: DynamicIndicatorState,
}

impl DynamicIndicatorFrameState {
    pub fn from_name(
        name: &str,
        options: &[Real],
        history_capacity: usize,
    ) -> Result<Self, IndicatorError> {
        let indicator = registry::find(name).ok_or_else(|| IndicatorError::UnknownIndicator {
            name: name.to_string(),
        })?;
        Self::new(indicator, options, history_capacity)
    }

    pub fn new(
        indicator: &'static dyn Indicator,
        options: &[Real],
        history_capacity: usize,
    ) -> Result<Self, IndicatorError> {
        Ok(Self {
            indicator,
            options: options.to_vec(),
            row_count: 0,
            state: DynamicIndicatorState::new(indicator, options, history_capacity)?,
        })
    }

    pub fn seed_columns(&mut self, inputs: &[&[Real]]) -> Result<IndicatorFrame, IndicatorError> {
        let frame = run_aligned(self.indicator, inputs, &self.options)?;
        self.state.seed_columns(inputs)?;
        self.row_count = frame.input_len;
        Ok(frame)
    }

    pub fn update(&mut self, input: &[Real]) -> Result<IndicatorUpdate, IndicatorError> {
        let row_index = self.row_count;
        self.row_count += 1;
        match self.state.update(input)? {
            Some(values) => Ok(IndicatorUpdate {
                row_index,
                values,
                valid: true,
            }),
            None => Ok(IndicatorUpdate {
                row_index,
                values: vec![0.0; self.indicator.metadata().output_names.len()],
                valid: false,
            }),
        }
    }

    pub fn row_count(&self) -> usize {
        self.row_count
    }
}
```

## Task 1: Add Row-Aligned Frame Model And Slice Batch Runner

**Files:**
- Modify: `/Users/dev/workspace2/hc_apps/tulipindicators/Cargo.toml`
- Modify: `/Users/dev/workspace2/hc_apps/tulipindicators/rust/src/lib.rs`
- Create: `/Users/dev/workspace2/hc_apps/tulipindicators/rust/src/frame.rs`
- Create: `/Users/dev/workspace2/hc_apps/tulipindicators/rust/tests/indicator_frame.rs`

- [x] **Step 1: Register the new test target**

In `/Users/dev/workspace2/hc_apps/tulipindicators/Cargo.toml`, add:

```toml
[[test]]
name = "indicator_frame"
path = "rust/tests/indicator_frame.rs"
```

- [x] **Step 2: Write failing frame tests**

Create `/Users/dev/workspace2/hc_apps/tulipindicators/rust/tests/indicator_frame.rs`:

```rust
use tulipindicators::{run_aligned, run_aligned_by_name, Indicator, Macd, Real, Rsi, Sma};

const EPSILON: Real = 1e-12;

fn assert_close(left: Real, right: Real) {
    let diff = (left - right).abs();
    assert!(
        diff <= EPSILON,
        "expected {right}, got {left}, diff {diff} exceeds {EPSILON}"
    );
}

#[test]
fn aligned_frame_keeps_input_len_and_masks_sma_warmup() {
    let closes = vec![100.0, 101.0, 102.0, 103.0, 104.0];
    let frame = run_aligned(&Sma, &[&closes], &[3.0]).expect("sma aligned frame");
    let expected = Sma.run_single(&[&closes], &[3.0]).expect("sma batch");
    let column = frame.column("sma").expect("sma column");

    assert_eq!(frame.indicator, "sma");
    assert_eq!(frame.input_len, closes.len());
    assert_eq!(frame.lookback, 2);
    assert_eq!(column.values.len(), closes.len());
    assert_eq!(column.valid, vec![false, false, true, true, true]);
    assert_eq!(column.values[0], 0.0);
    assert_eq!(column.values[1], 0.0);
    for (offset, expected_value) in expected.iter().copied().enumerate() {
        assert_close(column.values[frame.lookback + offset], expected_value);
    }
}

#[test]
fn aligned_frame_supports_registry_lookup_and_rsi() {
    let closes = vec![100.0, 101.0, 102.0, 101.0, 103.0, 104.0, 105.0];
    let frame = run_aligned_by_name("rsi", &[&closes], &[3.0]).expect("rsi aligned frame");
    let expected = Rsi.run_single(&[&closes], &[3.0]).expect("rsi batch");
    let column = frame.column("rsi").expect("rsi column");

    assert_eq!(frame.lookback, 3);
    assert_eq!(column.valid[..3], [false, false, false]);
    assert!(column.valid[3..].iter().all(|value| *value));
    for (offset, expected_value) in expected.iter().copied().enumerate() {
        assert_close(column.values[frame.lookback + offset], expected_value);
    }
}

#[test]
fn aligned_frame_supports_multi_output_indicators() {
    let closes = (0..80)
        .map(|index| 100.0 + index as Real * 0.4 + (index as Real * 0.13).sin())
        .collect::<Vec<_>>();
    let frame = run_aligned(&Macd, &[&closes], &[12.0, 26.0, 9.0]).expect("macd aligned");
    let batch = Macd.run(&[&closes], &[12.0, 26.0, 9.0]).expect("macd batch");

    assert_eq!(frame.columns.len(), Macd.metadata().output_names.len());
    for (column_index, output_name) in Macd.metadata().output_names.iter().enumerate() {
        let column = frame.column(output_name).expect("macd output column");
        assert_eq!(column.values.len(), closes.len());
        assert_eq!(column.valid.len(), closes.len());
        assert!(column.valid[..frame.lookback].iter().all(|value| !*value));
        assert!(column.valid[frame.lookback..].iter().all(|value| *value));
        for (offset, expected_value) in batch[column_index].iter().copied().enumerate() {
            assert_close(column.values[frame.lookback + offset], expected_value);
        }
    }
}
```

- [x] **Step 3: Run the failing test**

Run:

```bash
cargo test --manifest-path /Users/dev/workspace2/hc_apps/tulipindicators/Cargo.toml --test indicator_frame
```

Expected: FAIL because `run_aligned`, `run_aligned_by_name`, and `IndicatorFrame` do not exist.

- [x] **Step 4: Implement `rust/src/frame.rs`**

Create `/Users/dev/workspace2/hc_apps/tulipindicators/rust/src/frame.rs` using the complete code from the **Public Batch Types** section.

- [x] **Step 5: Export the frame API**

Modify `/Users/dev/workspace2/hc_apps/tulipindicators/rust/src/lib.rs`:

```rust
pub mod frame;
pub use crate::frame::{
    run_aligned, run_aligned_by_name, IndicatorColumn, IndicatorFrame,
};
```

Place `pub mod frame;` next to the other module declarations and place `pub use crate::frame::...` next to the core public re-exports.

- [x] **Step 6: Verify Task 1**

Run:

```bash
cargo test --manifest-path /Users/dev/workspace2/hc_apps/tulipindicators/Cargo.toml --test indicator_frame
```

Expected: PASS.

## Task 2: Add Optional Ndarray Public API

**Files:**
- Modify: `/Users/dev/workspace2/hc_apps/tulipindicators/Cargo.toml`
- Modify: `/Users/dev/workspace2/hc_apps/tulipindicators/rust/src/lib.rs`
- Create: `/Users/dev/workspace2/hc_apps/tulipindicators/rust/src/ndarray_api.rs`
- Create: `/Users/dev/workspace2/hc_apps/tulipindicators/rust/tests/ndarray_api.rs`

- [x] **Step 1: Add optional dependency and test target**

Modify `/Users/dev/workspace2/hc_apps/tulipindicators/Cargo.toml`:

```toml
[features]
default = []
ndarray = ["dep:ndarray"]

[dependencies]
ndarray = { version = "0.16", optional = true }

[[test]]
name = "ndarray_api"
path = "rust/tests/ndarray_api.rs"
required-features = ["ndarray"]
```

Keep the existing package metadata, lib path, bins, and tests unchanged.

- [x] **Step 2: Write failing ndarray tests**

Create `/Users/dev/workspace2/hc_apps/tulipindicators/rust/tests/ndarray_api.rs`:

```rust
use ndarray::{arr1, s};
use tulipindicators::{
    run_aligned, run_aligned_ndarray, run_aligned_ndarray_by_name, Indicator, Real, Rsi, Sma,
};

const EPSILON: Real = 1e-12;

fn assert_close(left: Real, right: Real) {
    let diff = (left - right).abs();
    assert!(
        diff <= EPSILON,
        "expected {right}, got {left}, diff {diff} exceeds {EPSILON}"
    );
}

#[test]
fn ndarray_runner_matches_slice_runner_for_contiguous_input() {
    let closes = arr1(&[100.0, 101.0, 102.0, 103.0, 104.0]);
    let from_ndarray = run_aligned_ndarray(&Sma, &[closes.view()], &[3.0]).expect("ndarray sma");
    let closes_vec = closes.to_vec();
    let from_slice = run_aligned(&Sma, &[&closes_vec], &[3.0]).expect("slice sma");

    assert_eq!(from_ndarray, from_slice);
}

#[test]
fn ndarray_runner_copies_non_contiguous_views_without_reordering_rows() {
    let full = arr1(&[100.0, 999.0, 101.0, 999.0, 102.0, 999.0, 103.0, 999.0, 104.0]);
    let compact = vec![100.0, 101.0, 102.0, 103.0, 104.0];
    let strided = full.slice(s![..;2]);

    let from_ndarray = run_aligned_ndarray_by_name("sma", &[strided], &[3.0]).expect("strided sma");
    let from_slice = run_aligned(&Sma, &[&compact], &[3.0]).expect("slice sma");

    assert_eq!(from_ndarray, from_slice);
}

#[test]
fn ndarray_runner_supports_rsi_for_alpha2_stat_dataset_views() {
    let closes = arr1(&[100.0, 101.0, 102.0, 101.0, 103.0, 104.0, 105.0]);
    let frame = run_aligned_ndarray(&Rsi, &[closes.view()], &[3.0]).expect("rsi ndarray");
    let expected = Rsi
        .run_single(&[closes.as_slice().expect("contiguous closes")], &[3.0])
        .expect("rsi batch");
    let column = frame.column("rsi").expect("rsi column");

    assert_eq!(frame.lookback, 3);
    for (offset, expected_value) in expected.iter().copied().enumerate() {
        assert_close(column.values[frame.lookback + offset], expected_value);
    }
}
```

- [x] **Step 3: Run the failing ndarray test**

Run:

```bash
cargo test --manifest-path /Users/dev/workspace2/hc_apps/tulipindicators/Cargo.toml --features ndarray --test ndarray_api
```

Expected: FAIL because the `ndarray` feature and exported functions do not exist yet.

- [x] **Step 4: Implement `rust/src/ndarray_api.rs`**

Create `/Users/dev/workspace2/hc_apps/tulipindicators/rust/src/ndarray_api.rs` using the complete code from the **Optional Ndarray Types** section.

- [x] **Step 5: Gate and export the ndarray API**

Modify `/Users/dev/workspace2/hc_apps/tulipindicators/rust/src/lib.rs`:

```rust
#[cfg(feature = "ndarray")]
pub mod ndarray_api;

#[cfg(feature = "ndarray")]
pub use crate::ndarray_api::{run_aligned_ndarray, run_aligned_ndarray_by_name};
```

Place the module declaration near other `pub mod` declarations and the re-export near the new frame exports.

- [x] **Step 6: Verify Task 2**

Run:

```bash
cargo test --manifest-path /Users/dev/workspace2/hc_apps/tulipindicators/Cargo.toml --features ndarray --test ndarray_api
```

Expected: PASS.

## Task 3: Add Row-Aligned Realtime Frame State

**Files:**
- Modify: `/Users/dev/workspace2/hc_apps/tulipindicators/Cargo.toml`
- Modify: `/Users/dev/workspace2/hc_apps/tulipindicators/rust/src/lib.rs`
- Create: `/Users/dev/workspace2/hc_apps/tulipindicators/rust/src/frame_state.rs`
- Create: `/Users/dev/workspace2/hc_apps/tulipindicators/rust/tests/frame_state.rs`

- [x] **Step 1: Register the frame-state test target**

Add this to `/Users/dev/workspace2/hc_apps/tulipindicators/Cargo.toml`:

```toml
[[test]]
name = "frame_state"
path = "rust/tests/frame_state.rs"
```

- [x] **Step 2: Write failing realtime state tests**

Create `/Users/dev/workspace2/hc_apps/tulipindicators/rust/tests/frame_state.rs`:

```rust
use tulipindicators::{
    run_aligned, DynamicIndicatorFrameState, Indicator, Real, Rsi, Sma,
};

const EPSILON: Real = 1e-12;

fn assert_close(left: Real, right: Real) {
    let diff = (left - right).abs();
    assert!(
        diff <= EPSILON,
        "expected {right}, got {left}, diff {diff} exceeds {EPSILON}"
    );
}

#[test]
fn frame_state_emits_invalid_warmup_rows_then_valid_updates() {
    let mut state = DynamicIndicatorFrameState::from_name("sma", &[3.0], 8).expect("sma frame state");
    let input = [100.0, 101.0, 102.0, 103.0];

    let first = state.update(&[input[0]]).expect("first update");
    assert_eq!(first.row_index, 0);
    assert!(!first.valid);
    assert_eq!(first.values, vec![0.0]);

    let second = state.update(&[input[1]]).expect("second update");
    assert_eq!(second.row_index, 1);
    assert!(!second.valid);

    let third = state.update(&[input[2]]).expect("third update");
    assert_eq!(third.row_index, 2);
    assert!(third.valid);
    assert_close(third.values[0], 101.0);

    let fourth = state.update(&[input[3]]).expect("fourth update");
    assert_eq!(fourth.row_index, 3);
    assert!(fourth.valid);
    assert_close(fourth.values[0], 102.0);
    assert_eq!(state.row_count(), 4);
}

#[test]
fn frame_state_seed_columns_returns_same_frame_as_batch_runner() {
    let closes = vec![100.0, 101.0, 102.0, 101.0, 103.0, 104.0, 105.0];
    let expected = run_aligned(&Rsi, &[&closes], &[3.0]).expect("batch frame");
    let mut state = DynamicIndicatorFrameState::new(&Rsi, &[3.0], closes.len()).expect("rsi frame state");
    let seeded = state.seed_columns(&[&closes]).expect("seeded frame");

    assert_eq!(seeded, expected);
    assert_eq!(state.row_count(), closes.len());

    let next = state.update(&[106.0]).expect("next update");
    let mut extended = closes.clone();
    extended.push(106.0);
    let extended_batch = Rsi.run_single(&[&extended], &[3.0]).expect("extended batch");
    assert!(next.valid);
    assert_close(next.values[0], *extended_batch.last().expect("latest rsi"));
}

#[test]
fn frame_state_rejects_unknown_indicator_by_name() {
    let error = DynamicIndicatorFrameState::from_name("not_real", &[3.0], 8)
        .expect_err("unknown indicator should fail");
    assert_eq!(error.to_string(), "unknown indicator `not_real`");
}
```

- [x] **Step 3: Run the failing frame-state test**

Run:

```bash
cargo test --manifest-path /Users/dev/workspace2/hc_apps/tulipindicators/Cargo.toml --test frame_state
```

Expected: FAIL because `DynamicIndicatorFrameState` and `IndicatorUpdate` do not exist yet.

- [x] **Step 4: Implement `rust/src/frame_state.rs`**

Create `/Users/dev/workspace2/hc_apps/tulipindicators/rust/src/frame_state.rs` using the complete code from the **Realtime Update Types** section.

- [x] **Step 5: Export the frame-state API**

Modify `/Users/dev/workspace2/hc_apps/tulipindicators/rust/src/lib.rs`:

```rust
pub mod frame_state;
pub use crate::frame_state::{DynamicIndicatorFrameState, IndicatorUpdate};
```

- [x] **Step 6: Verify Task 3**

Run:

```bash
cargo test --manifest-path /Users/dev/workspace2/hc_apps/tulipindicators/Cargo.toml --test frame_state
```

Expected: PASS.

## Task 4: Add Documentation And Alpha2-Facing Example

**Files:**
- Modify: `/Users/dev/workspace2/hc_apps/tulipindicators/README.md`
- Modify: `/Users/dev/workspace2/hc_apps/tulipindicators/rust/src/lib.rs`
- Create: `/Users/dev/workspace2/hc_apps/tulipindicators/examples/ndarray_indicator_frame.rs`
- Create: `/Users/dev/workspace2/hc_apps/tulipindicators/tutorials/indicator-frame-api.md`
- Create: `/Users/dev/workspace2/hc_apps/tulipindicators/tutorials/commit/0151-add-row-aligned-indicator-frame.md`

- [x] **Step 1: Add an example to Cargo**

Add this to `/Users/dev/workspace2/hc_apps/tulipindicators/Cargo.toml`:

```toml
[[example]]
name = "ndarray-indicator-frame"
path = "examples/ndarray_indicator_frame.rs"
required-features = ["ndarray"]
```

- [x] **Step 2: Create the ndarray example**

Create `/Users/dev/workspace2/hc_apps/tulipindicators/examples/ndarray_indicator_frame.rs`:

```rust
use ndarray::arr1;
use tulipindicators::{run_aligned_ndarray_by_name, Real};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let close = arr1(&[
        100.0, 101.0, 102.0, 101.0, 103.0, 104.0, 105.0, 106.0,
    ]);
    let frame = run_aligned_ndarray_by_name("rsi", &[close.view()], &[3.0])?;
    let rsi = frame.column("rsi").expect("RSI output column");

    for row in 0..frame.input_len {
        if rsi.valid[row] {
            let value: Real = rsi.values[row];
            println!("row={row} rsi={value:.6}");
        } else {
            println!("row={row} rsi=<warmup>");
        }
    }

    Ok(())
}
```

- [x] **Step 3: Update README Rust API section**

In `/Users/dev/workspace2/hc_apps/tulipindicators/README.md`, add this subsection after the current dynamic state example:

```markdown
### Row-aligned frames for alpha2-style consumers

The classic Tulip output shape is short: an indicator with a `lookback` of 14
returns `input_len - 14` values. Alpha2-style consumers often need row-aligned
series instead, because charts, statistics, and strategies share the same bar
index.

Use `run_aligned(...)` or `run_aligned_by_name(...)` when you want input-length
output columns with an explicit `valid` mask. Enable the optional `ndarray`
feature to call the same frame API from `ndarray::ArrayView1<Real>` without
rewriting the indicator kernels around ndarray.
```

- [x] **Step 4: Add crate-level docs**

In `/Users/dev/workspace2/hc_apps/tulipindicators/rust/src/lib.rs`, add these bullets to the public API list:

```rust
//! - row-aligned frames through [`IndicatorFrame`] and [`run_aligned`]
//! - optional ndarray inputs through `run_aligned_ndarray` when the `ndarray` feature is enabled
```

Add a short example below the batch example:

```rust
//! # Row-aligned frame example
//!
//! ```
//! use tulipindicators::{run_aligned, Real, Sma};
//!
//! let closes: Vec<Real> = vec![100.0, 101.0, 102.0, 103.0, 104.0];
//! let frame = run_aligned(&Sma, &[&closes], &[3.0])?;
//! let sma = frame.column("sma").expect("sma output");
//! assert_eq!(sma.valid, vec![false, false, true, true, true]);
//! # Ok::<(), tulipindicators::IndicatorError>(())
//! ```
```

- [x] **Step 5: Create the tutorial**

Create `/Users/dev/workspace2/hc_apps/tulipindicators/tutorials/indicator-frame-api.md`:

```markdown
# Indicator Frame API

## 背景

传统 Tulip API 返回短数组：指标在 warmup 完成之前没有输出，所以输出长度通常是 `input_len - lookback`。这对纯指标库是自然的，但对 alpha2 这类交易平台不够直接，因为图表、统计、策略都围绕同一根 bar 时间轴工作。

## 核心模型

`IndicatorFrame` 把指标结果重新贴回原始输入行号：

- `input_len` 是输入行数
- `lookback` 是首个有效输出前的 warmup 行数
- 每个 `IndicatorColumn` 都有 `values` 和 `valid`
- `values.len() == valid.len() == input_len`
- warmup 行的 `valid=false`，值保留为 `0.0`

## 为什么不用 NaN 代表无效

`valid` mask 比 NaN 更适合 alpha2：

- 图表可以选择跳过或断线
- 统计模块可以直接把 mask 传给 ndarray-first kernels
- 策略可以明确区分 warmup 和真实数值

## Batch 路径

```rust
use tulipindicators::{run_aligned_by_name, Real};

let close: Vec<Real> = vec![100.0, 101.0, 102.0, 103.0, 104.0];
let frame = run_aligned_by_name("sma", &[&close], &[3.0])?;
let sma = frame.column("sma").expect("sma output");
assert_eq!(sma.valid, vec![false, false, true, true, true]);
# Ok::<(), tulipindicators::IndicatorError>(())
```

## Ndarray 路径

启用 `ndarray` feature 后，可以从 `ArrayView1<Real>` 直接运行：

```rust
use ndarray::arr1;
use tulipindicators::run_aligned_ndarray_by_name;

let close = arr1(&[100.0, 101.0, 102.0, 103.0, 104.0]);
let frame = run_aligned_ndarray_by_name("sma", &[close.view()], &[3.0])?;
assert_eq!(frame.input_len, 5);
# Ok::<(), tulipindicators::IndicatorError>(())
```

连续 ndarray view 会零拷贝转成 slice；非连续 view 会复制到临时 buffer，保证逻辑行顺序不变。

## Realtime 路径

`DynamicIndicatorFrameState` 用同一套 indicator registry 和 options，但每次 `update(...)` 返回 row-indexed `IndicatorUpdate`：

```rust
use tulipindicators::DynamicIndicatorFrameState;

let mut state = DynamicIndicatorFrameState::from_name("sma", &[3.0], 32)?;
let update = state.update(&[100.0])?;
assert_eq!(update.row_index, 0);
assert!(!update.valid);
# Ok::<(), tulipindicators::IndicatorError>(())
```

这样 alpha2 可以把 tick 合成 bar 后推给技术指标状态，再把同一份 update 分发给图表、统计缓存和策略读取层。

## 与 alpha2 的边界

`tulipindicators` 不依赖 alpha2 的 `StatDataset`、setup ledger、图表组件或策略运行时。alpha2 负责把自己的 bar store / indicator store 转成 `ArrayView1<Real>` 或每行输入；`tulipindicators` 只负责指标语义、输出对齐、实时更新和测试基线。
```

- [x] **Step 6: Create the required commit tutorial**

Create `/Users/dev/workspace2/hc_apps/tulipindicators/tutorials/commit/0151-add-row-aligned-indicator-frame.md`:

```markdown
# 给 alpha2 增加行对齐指标帧边界

## 背景

alpha2 的图表、统计和策略都围绕同一根 bar 时间轴工作。传统 Tulip 指标返回短数组，虽然适合独立指标库，但会让 alpha2 每个消费方都重复处理 lookback 和行号对齐。

## 主要目标

这次提交把 `tulipindicators` 的 Rust 公共边界扩展成 row-aligned frame：指标库继续保留已有 slice-first 高性能 kernel，但对 alpha2 这类平台暴露更直接的 `IndicatorFrame`、可选 ndarray 输入和实时 row update。

## 改动概览

- 新增 `IndicatorFrame` / `IndicatorColumn`，把短输出贴回 input-length 行号。
- 新增 slice batch runner 和可选 ndarray runner。
- 新增 `DynamicIndicatorFrameState`，用于 tick/bar 实时更新路径。
- 增加测试覆盖 single-output、multi-output、registry、非连续 ndarray view、seed/update parity。

## 关键知识

warmup 行不使用 NaN 作为主要缺失语义，而是使用 `valid=false`。这样统计模块可以直接使用 mask，图表可以控制断线/隐藏，策略也能明确判断指标是否已准备好。

## 验证

- `cargo test --manifest-path /Users/dev/workspace2/hc_apps/tulipindicators/Cargo.toml --test indicator_frame`：PASS
- `cargo test --manifest-path /Users/dev/workspace2/hc_apps/tulipindicators/Cargo.toml --features ndarray --test ndarray_api`：PASS
- `cargo test --manifest-path /Users/dev/workspace2/hc_apps/tulipindicators/Cargo.toml --test frame_state`：PASS
- `cargo test --manifest-path /Users/dev/workspace2/hc_apps/tulipindicators/Cargo.toml --all-features`：PASS

## 未覆盖项

- 本次不接入 alpha2；alpha2 后续只消费这个公共 API。
- 本次不把每个指标内部 kernel 改成 ndarray；内部仍以 slice-first 实现保持性能和可读性。
- 本次不改变 C API、amalgamation 或现有 Tulip 短输出语义。
```

If execution splits the implementation into several commits, replace this single tutorial with one tutorial per commit, starting from the next available four-digit number at execution time.

- [x] **Step 7: Verify Task 4**

Run:

```bash
cargo test --manifest-path /Users/dev/workspace2/hc_apps/tulipindicators/Cargo.toml --features ndarray --example ndarray-indicator-frame
cargo test --manifest-path /Users/dev/workspace2/hc_apps/tulipindicators/Cargo.toml --doc --features ndarray
```

Expected: PASS.

## Task 5: Full Verification And Commit

**Files:**
- All files from Tasks 1-4.

- [x] **Step 1: Format**

Run:

```bash
cargo fmt --manifest-path /Users/dev/workspace2/hc_apps/tulipindicators/Cargo.toml --all --check
```

Expected: PASS.

- [x] **Step 2: Run default tests**

Run:

```bash
cargo test --manifest-path /Users/dev/workspace2/hc_apps/tulipindicators/Cargo.toml
```

Expected: PASS.

- [x] **Step 3: Run all-feature tests**

Run:

```bash
cargo test --manifest-path /Users/dev/workspace2/hc_apps/tulipindicators/Cargo.toml --all-features
```

Expected: PASS.

- [x] **Step 4: Run clippy**

Run:

```bash
cargo clippy --manifest-path /Users/dev/workspace2/hc_apps/tulipindicators/Cargo.toml --all-targets --all-features
```

Expected: PASS.

- [x] **Step 5: Check diff hygiene**

Run:

```bash
git -C /Users/dev/workspace2/hc_apps/tulipindicators diff --check
git -C /Users/dev/workspace2/hc_apps/tulipindicators status --short --branch
```

Expected: `diff --check` exits 0. Status shows only intended files.

- [x] **Step 6: Commit**

Use the root `hc_apps` commit format:

```bash
git -C /Users/dev/workspace2/hc_apps/tulipindicators add \
  Cargo.toml \
  README.md \
  rust/src/lib.rs \
  rust/src/frame.rs \
  rust/src/ndarray_api.rs \
  rust/src/frame_state.rs \
  rust/tests/indicator_frame.rs \
  rust/tests/ndarray_api.rs \
  rust/tests/frame_state.rs \
  examples/ndarray_indicator_frame.rs \
  tutorials/indicator-frame-api.md \
  tutorials/commit/0151-add-row-aligned-indicator-frame.md

git -C /Users/dev/workspace2/hc_apps/tulipindicators commit \
  -m "feat(tulipindicators-frame): add row-aligned ndarray indicator frames" \
  -m "Expose a platform-friendly indicator output boundary for alpha2 while preserving the existing slice-first kernels and Tulip short-output semantics for current callers." \
  -m "Changes:
- add IndicatorFrame and IndicatorColumn to align indicator outputs back to input row indexes with explicit validity masks
- add slice and optional ndarray runners so alpha2 can pass StatDataset-derived ArrayView inputs without rewriting indicator kernels
- add DynamicIndicatorFrameState for realtime bar updates that produce row-indexed valid/invalid updates
- document the frame API and add an alpha2-style ndarray example" \
  -m "Verification:
- cargo fmt --manifest-path /Users/dev/workspace2/hc_apps/tulipindicators/Cargo.toml --all --check (PASS)
- cargo test --manifest-path /Users/dev/workspace2/hc_apps/tulipindicators/Cargo.toml (PASS)
- cargo test --manifest-path /Users/dev/workspace2/hc_apps/tulipindicators/Cargo.toml --all-features (PASS)
- cargo clippy --manifest-path /Users/dev/workspace2/hc_apps/tulipindicators/Cargo.toml --all-targets --all-features (PASS)
- git -C /Users/dev/workspace2/hc_apps/tulipindicators diff --check (PASS)" \
  -m "Not included:
- alpha2 integration is intentionally left for a follow-up consumer-side plan
- existing C API, C generated artifacts, and Tulip short-output batch API remain unchanged
- indicator internals are not rewritten around ndarray; ndarray is a public input boundary only"
```

## Follow-Up Alpha2 Integration Plan

After this library plan lands, create a separate alpha2 plan. That plan should:

- Add `tulipindicators = { path = "../../../../tulipindicators", features = ["ndarray"] }` to the alpha2 consumer crate that owns technical analysis.
- Build an `IndicatorStore` in alpha2, not in tulipindicators.
- Convert alpha2 `StatDataset` or bar-store columns into ndarray views.
- Call `run_aligned_ndarray_by_name(...)` for batch chart/history initialization.
- Use `DynamicIndicatorFrameState` for bar append/update.
- Project `IndicatorFrame` columns into chart series, strategy latest/window access, and stat-kernel vectors/matrices.
- Add alpha2 tests that prove one SMA/RSI output can feed both chart model and stat-kernel summary without recomputing or hand-aligning lookback.

## Self-Review

- Spec coverage: the plan covers the long-term CTP tick -> bar -> technical indicator -> chart/stat/strategy path by adding row-aligned batch frames, ndarray input support, and realtime updates.
- Boundary check: `tulipindicators` does not depend on alpha2 `StatDataset`, chart models, strategy runtime, or setup evidence.
- Performance check: existing slice-first indicator kernels remain the execution core; ndarray is only a public view adapter.
- Compatibility check: existing `Indicator::run`, `run_single`, `run_in_place`, stream, state, C code, and C generated artifacts remain unchanged.
- Test coverage: tests cover single-output, multi-output, registry lookup, non-contiguous ndarray inputs, realtime warmup, seeded frame parity, docs, and examples.
