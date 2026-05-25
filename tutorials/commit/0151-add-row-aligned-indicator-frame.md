# Commit 0151: Add Row-Aligned Indicator Frames

## Why

Alpha2 needs technical indicators to serve three consumers from the same data
flow: charts, statistical validation, and strategies. The existing Tulip-style
batch API returns short output series after warmup, which is efficient but makes
row alignment each consumer's responsibility.

This change adds a frame layer so indicator outputs can stay aligned to the
original input rows without rewriting the generated indicator kernels around a
new storage type.

## What Changed

- Added `IndicatorFrame` and `IndicatorColumn` for input-length-aligned batch
  outputs with explicit warmup validity masks.
- Added `DynamicIndicatorFrameState` and `IndicatorUpdate` for realtime
  row-indexed updates on top of `DynamicIndicatorState`.
- Added an optional `ndarray` feature with `run_aligned_ndarray(...)` helpers
  that borrow contiguous views and copy non-contiguous views only at the adapter
  boundary.
- Added frame, state, ndarray, and example coverage for the new API.
- Documented the frame boundary in the README and
  `tutorials/indicator-frame-api.md`.

## Verification

Run from `/Users/dev/workspace2/hc_apps/tulipindicators`:

```bash
cargo test --manifest-path /Users/dev/workspace2/hc_apps/tulipindicators/Cargo.toml --test indicator_frame --test frame_state
cargo test --manifest-path /Users/dev/workspace2/hc_apps/tulipindicators/Cargo.toml --features ndarray --test ndarray_api --example ndarray-indicator-frame
```

Full release checks should also include the all-target/all-feature commands used
by the final commit message.

## Not Included

- Alpha2 does not consume the new frame API yet.
- Indicator kernels remain slice-first; ndarray is an adapter boundary, not the
  internal implementation model.
- No new C API is exposed for the frame layer.
