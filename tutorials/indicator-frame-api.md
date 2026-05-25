# Indicator Frame API

This page covers the row-aligned frame layer. It is the boundary alpha2 should
use when chart, statistics, and strategy code need the same technical-indicator
series.

## Why Frames Exist

The core Tulip indicator contract returns short output series. For example, a
3-period SMA over five input rows returns three values because rows 0 and 1 are
warmup.

That shape is efficient for pure indicator math, but it is awkward for consumers
that think in input rows:

- charts want one row per market-data bar or tick bucket
- statistics wants vectors that can be joined into matrices
- strategies often need both the latest value and a historical row window

`IndicatorFrame` keeps the fast slice-first kernels and adds a stable public
shape above them. Each output column has the same length as the input and a
`valid` mask that marks which rows have real indicator values.

## Batch Frame

Use `run_aligned(...)` when the indicator handle is known, or
`run_aligned_by_name(...)` when it comes from the registry.

```rust
use tulipindicators::{run_aligned_by_name, Real};

fn main() -> Result<(), tulipindicators::IndicatorError> {
    let closes: Vec<Real> = vec![1.0, 2.0, 3.0, 4.0, 5.0];
    let frame = run_aligned_by_name("sma", &[&closes], &[3.0])?;
    let sma = frame.column("sma").expect("sma output column");

    assert_eq!(frame.input_len, closes.len());
    assert_eq!(frame.lookback, 2);
    assert_eq!(sma.valid, vec![false, false, true, true, true]);
    assert_eq!(sma.values, vec![0.0, 0.0, 2.0, 3.0, 4.0]);

    Ok(())
}
```

Warmup rows use `0.0` as a placeholder value. Always check `valid[row]` before
treating a value as a real indicator output.

## Multiple Outputs

Multi-output indicators keep one column per metadata output name.

```rust
use tulipindicators::{run_aligned_by_name, Real};

fn main() -> Result<(), tulipindicators::IndicatorError> {
    let closes: Vec<Real> = vec![10.0, 11.0, 12.0, 13.0, 14.0];
    let frame = run_aligned_by_name("bbands", &[&closes], &[3.0, 2.0])?;

    let lower = frame.column("bbands_lower").expect("lower band");
    let middle = frame.column("bbands_middle").expect("middle band");
    let upper = frame.column("bbands_upper").expect("upper band");

    assert_eq!(lower.valid, middle.valid);
    assert_eq!(middle.valid, upper.valid);

    Ok(())
}
```

The output column names are the exact names from `IndicatorMetadata`, so a UI or
strategy can store them without guessing display order.

## Ndarray Adapter

Enable the optional feature when callers already have ndarray arrays:

```toml
[dependencies]
tulipindicators = { path = "../tulipindicators", features = ["ndarray"] }
```

```rust
use ndarray::array;
use tulipindicators::run_aligned_ndarray_by_name;

fn main() -> Result<(), tulipindicators::IndicatorError> {
    let closes = array![100.0, 101.0, 102.0, 101.5, 103.0];
    let frame = run_aligned_ndarray_by_name("sma", &[closes.view()], &[3.0])?;

    assert_eq!(frame.input_len, closes.len());
    Ok(())
}
```

The adapter borrows contiguous one-dimensional views. If a view is strided or
otherwise non-contiguous, it copies that input into an owned temporary slice and
then calls the same slice-first frame runner. Indicator implementations do not
need to know about ndarray.

## Realtime Frame State

Use `DynamicIndicatorFrameState` when rows arrive incrementally and the caller
needs input-row indexes.

```rust
use tulipindicators::DynamicIndicatorFrameState;

fn main() -> Result<(), tulipindicators::IndicatorError> {
    let mut state = DynamicIndicatorFrameState::from_name("sma", &[3.0], 32)?;

    let warmup = state.update(&[1.0])?;
    assert!(!warmup.valid);
    assert_eq!(warmup.values, vec![0.0]);

    assert!(!state.update(&[2.0])?.valid);

    let update = state.update(&[3.0])?;
    assert_eq!(update.row_index, 2);
    assert!(update.valid);
    assert_eq!(update.values, vec![2.0]);

    Ok(())
}
```

The wrapper preserves the original row index even during warmup. This is useful
when a live chart, a statistics cache, and a strategy runtime all subscribe to
the same stream and need to agree on which market-data row produced which
indicator output.

## Alpha2 Boundary

For alpha2, the intended flow is:

1. CTP ticks are normalized and aggregated into bars or tick buckets.
2. The technical-indicator layer receives aligned input columns.
3. `IndicatorFrame` or `IndicatorUpdate` is published to chart, statistics, and
   strategy consumers.
4. Statistical code can convert valid frame columns into ndarray matrices when
   it needs matrix operations.

This keeps one source of truth for indicator math while avoiding a forced
ndarray rewrite of every generated Tulip kernel.
