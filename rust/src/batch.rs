//! Zero-intermediate-allocation, NaN-aligned batch indicator evaluation, indicator nesting,
//! and reusable workspaces tailored for `alpha2` charts and strategy backtests.
//!
//! Unlike Tulip's legacy C-style short outputs or the old dual-allocation `(Vec<f64>, Vec<bool>)`
//! frame layer, every column here is aligned 1:1 with the input series using `Real::NAN` for
//! warmup / invalid slots and writes directly into `out[lookback..]` via `Indicator::run_in_place`.

use crate::catalog;
use crate::core::error::IndicatorError;
use crate::core::indicator::{ensure_output_len, validate_output_slices, Indicator};
use crate::core::types::{OhlcvView, OutputPlotKind, Real, MAX_INDICATOR_INPUTS};
use crate::registry;

/// One row-aligned output column using `Real::NAN` for leading warmup and invalid slots.
#[derive(Debug, Clone, PartialEq)]
pub struct AlignedColumn {
    /// Output column name matching `IndicatorMetadata::output_names`.
    pub name: &'static str,
    /// Recommended chart plot style.
    pub plot: OutputPlotKind,
    /// Values aligned 1:1 with input rows (`Real::NAN` for warmup/invalid rows).
    pub values: Vec<Real>,
}

impl AlignedColumn {
    /// Number of aligned rows.
    #[inline]
    pub fn len(&self) -> usize {
        self.values.len()
    }

    /// Returns `true` when the column has zero rows.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    /// Borrow the underlying NaN-aligned slice (zero-copy feed for strategies or nested indicators).
    #[inline]
    pub fn as_slice(&self) -> &[Real] {
        &self.values
    }

    /// Read a finite value at `index`, returning `None` for warmup/NaN/out-of-bounds.
    #[inline]
    pub fn get(&self, index: usize) -> Option<Real> {
        self.values.get(index).copied().filter(|v| v.is_finite())
    }

    /// Returns `true` if `index` is in bounds and holds a finite value.
    #[inline]
    pub fn is_valid(&self, index: usize) -> bool {
        self.values.get(index).is_some_and(|v| v.is_finite())
    }

    /// Convert to `Vec<Option<Real>>` for JSON/IPC boundaries that serialize `None` as `null`.
    pub fn to_options(&self) -> Vec<Option<Real>> {
        self.values
            .iter()
            .map(|&v| v.is_finite().then_some(v))
            .collect()
    }
}

/// Complete row-aligned output frame from one batch indicator evaluation.
#[derive(Debug, Clone, PartialEq)]
pub struct AlignedFrame {
    /// Registry name of the evaluated indicator.
    pub indicator: &'static str,
    /// Whether this frame overlays on the price axis (inherits upstream `is_overlay` when nested).
    pub is_overlay: bool,
    /// Number of aligned input rows.
    pub input_len: usize,
    /// Effective number of leading warmup rows before the first valid output.
    pub lookback: usize,
    /// One NaN-aligned column per indicator output.
    pub columns: Vec<AlignedColumn>,
}

impl AlignedFrame {
    /// Look up an output column by metadata output name.
    pub fn column(&self, name: &str) -> Option<&AlignedColumn> {
        self.columns.iter().find(|col| col.name == name)
    }

    /// Return the primary (first) output column, if any.
    #[inline]
    pub fn primary(&self) -> Option<&AlignedColumn> {
        self.columns.first()
    }

    /// Return the primary (first) output slice, or `&[]` if empty.
    #[inline]
    pub fn primary_slice(&self) -> &[Real] {
        self.columns.first().map_or(&[], AlignedColumn::as_slice)
    }
}

/// Write NaN-aligned indicator outputs directly into caller-owned buffers using `run_in_place`.
///
/// Each buffer in `outputs` must have length `>= input_len`. Warmup prefix `[0..lookback.min(n))`
/// is filled with `Real::NAN`, and `[lookback..n)` is written directly by `indicator.run_in_place`
/// with zero intermediate `Vec<Vec<Real>>` allocation.
pub fn eval_into(
    indicator: &dyn Indicator,
    inputs: &[&[Real]],
    options: &[Real],
    outputs: &mut [&mut [Real]],
) -> Result<usize, IndicatorError> {
    let meta = indicator.metadata();
    let input_len = validate_aligned_inputs(meta.name, meta.input_names.len(), inputs)?;
    let lookback = indicator.lookback(options)?;
    let out_count = meta.output_names.len();
    validate_output_slices(meta, outputs, out_count)?;
    for (idx, out) in outputs.iter().enumerate() {
        ensure_output_len(meta, out.len(), input_len, idx)?;
    }

    let warmup = lookback.min(input_len);
    for out in outputs.iter_mut() {
        out[..warmup].fill(Real::NAN);
    }

    if input_len > lookback {
        let mut tail_slices: Vec<&mut [Real]> = outputs
            .iter_mut()
            .map(|out| &mut out[lookback..input_len])
            .collect();
        let produced = indicator.run_in_place(inputs, options, &mut tail_slices)?;
        let expected = input_len - lookback;
        if produced != expected {
            return Err(IndicatorError::InternalInvariant {
                indicator: meta.name,
                reason: "run_in_place produced unexpected output length",
            });
        }
    }

    Ok(warmup)
}

/// Write NaN-aligned outputs directly into caller-owned buffers from an [`OhlcvView`].
///
/// Stack-binds the indicator's typed input slots with zero heap allocation.
pub fn eval_ohlcv_into(
    indicator: &dyn Indicator,
    ohlcv: &OhlcvView<'_>,
    options: &[Real],
    outputs: &mut [&mut [Real]],
) -> Result<usize, IndicatorError> {
    let meta = indicator.metadata();
    let (slots, count) = meta.input_slots();
    let mut bound: [&[Real]; MAX_INDICATOR_INPUTS] = [&[]; MAX_INDICATOR_INPUTS];
    let (bound_count, _) = ohlcv.bind_slots(meta.name, &slots[..count], &mut bound)?;
    eval_into(indicator, &bound[..bound_count], options, outputs)
}

/// Evaluate a static indicator handle directly on an [`OhlcvView`] and return an [`AlignedFrame`].
///
/// Performs a single allocation per output column (no intermediate short `Vec` or `Vec<bool>`).
pub fn eval_ohlcv_indicator(
    indicator: &dyn Indicator,
    ohlcv: &OhlcvView<'_>,
    options: &[Real],
) -> Result<AlignedFrame, IndicatorError> {
    let meta = indicator.metadata();
    let (slots, count) = meta.input_slots();
    let mut bound: [&[Real]; MAX_INDICATOR_INPUTS] = [&[]; MAX_INDICATOR_INPUTS];
    let (bound_count, input_len) = ohlcv.bind_slots(meta.name, &slots[..count], &mut bound)?;

    let mut columns: Vec<AlignedColumn> = meta
        .output_names
        .iter()
        .map(|&out_name| AlignedColumn {
            name: out_name,
            plot: catalog::output_plot_kind(meta.name, out_name),
            values: vec![Real::NAN; input_len],
        })
        .collect();

    let lookback = {
        let mut out_slices: Vec<&mut [Real]> = columns
            .iter_mut()
            .map(|c| c.values.as_mut_slice())
            .collect();
        eval_into(indicator, &bound[..bound_count], options, &mut out_slices)?
    };

    Ok(AlignedFrame {
        indicator: meta.name,
        is_overlay: meta.is_overlay(),
        input_len,
        lookback,
        columns,
    })
}

/// Evaluate a registered indicator by name directly on an [`OhlcvView`].
pub fn eval_ohlcv(
    name: &str,
    ohlcv: &OhlcvView<'_>,
    options: &[Real],
) -> Result<AlignedFrame, IndicatorError> {
    let indicator = registry::find(name).ok_or_else(|| IndicatorError::UnknownIndicator {
        name: name.to_string(),
    })?;
    eval_ohlcv_indicator(indicator, ohlcv, options)
}

/// Evaluate a single-series indicator on an arbitrary slice (which may contain leading `NaN`
/// warmup slots from an upstream indicator), writing NaN-aligned outputs into `outputs`.
///
/// Automatically strips any leading non-finite prefix, runs zero-copy `eval_into` when the
/// valid suffix is finite (or forward-fills sparse internal NaN holes via `scratch`), and
/// returns the effective combined lookback (`first_valid + inner_lookback`).
pub fn eval_series_into(
    indicator: &dyn Indicator,
    series: &[Real],
    options: &[Real],
    outputs: &mut [&mut [Real]],
    scratch: Option<&mut Vec<Real>>,
) -> Result<usize, IndicatorError> {
    let meta = indicator.metadata();
    if !meta.supports_single_series() {
        return Err(IndicatorError::NotSingleSeries {
            indicator: meta.name,
        });
    }
    let total_len = series.len();
    let out_count = meta.output_names.len();
    validate_output_slices(meta, outputs, out_count)?;
    for (idx, out) in outputs.iter().enumerate() {
        ensure_output_len(meta, out.len(), total_len, idx)?;
    }

    // Validate options even if series is entirely NaN so bad parameters fail fast.
    let _ = indicator.lookback(options)?;

    let Some(offset) = series.iter().position(|v| v.is_finite()) else {
        for out in outputs.iter_mut() {
            out[..total_len].fill(Real::NAN);
        }
        return Ok(total_len);
    };

    for out in outputs.iter_mut() {
        out[..offset].fill(Real::NAN);
    }

    let suffix = &series[offset..];
    let has_internal_nan = suffix.iter().any(|v| !v.is_finite());

    let mut tail_slices: Vec<&mut [Real]> = outputs
        .iter_mut()
        .map(|out| &mut out[offset..total_len])
        .collect();

    let inner_lookback = if !has_internal_nan {
        eval_into(indicator, &[suffix], options, &mut tail_slices)?
    } else {
        let mut owned_buf = Vec::new();
        let buf = match scratch {
            Some(s) => {
                s.clear();
                s.reserve(suffix.len());
                s
            }
            None => {
                owned_buf.reserve(suffix.len());
                &mut owned_buf
            }
        };
        let mut last = suffix[0];
        for &v in suffix {
            if v.is_finite() {
                last = v;
            }
            buf.push(last);
        }
        eval_into(indicator, &[buf.as_slice()], options, &mut tail_slices)?
    };

    Ok((offset + inner_lookback).min(total_len))
}

/// Evaluate a single-series indicator handle on a slice (handling leading `NaN` warmup cleanly).
pub fn eval_series_indicator(
    indicator: &dyn Indicator,
    series: &[Real],
    options: &[Real],
) -> Result<AlignedFrame, IndicatorError> {
    let meta = indicator.metadata();
    if !meta.supports_single_series() {
        return Err(IndicatorError::NotSingleSeries {
            indicator: meta.name,
        });
    }
    let total_len = series.len();
    let mut columns: Vec<AlignedColumn> = meta
        .output_names
        .iter()
        .map(|&out_name| AlignedColumn {
            name: out_name,
            plot: catalog::output_plot_kind(meta.name, out_name),
            values: vec![Real::NAN; total_len],
        })
        .collect();

    let lookback = {
        let mut out_slices: Vec<&mut [Real]> = columns
            .iter_mut()
            .map(|c| c.values.as_mut_slice())
            .collect();
        eval_series_into(indicator, series, options, &mut out_slices, None)?
    };

    Ok(AlignedFrame {
        indicator: meta.name,
        is_overlay: meta.is_overlay(),
        input_len: total_len,
        lookback,
        columns,
    })
}

/// Evaluate a single-series indicator by registry name on a slice (with automatic NaN warmup handling).
pub fn eval_series(
    name: &str,
    series: &[Real],
    options: &[Real],
) -> Result<AlignedFrame, IndicatorError> {
    let indicator = registry::find(name).ok_or_else(|| IndicatorError::UnknownIndicator {
        name: name.to_string(),
    })?;
    eval_series_indicator(indicator, series, options)
}

/// Evaluate an indicator nested on top of an upstream indicator's output column (e.g. `SMA(RSI(14), 5)`).
///
/// The resulting [`AlignedFrame`] inherits `is_overlay` from the upstream indicator so smoothing
/// an oscillator (`RSI`/`OBV`/`KDJ`/`BIAS`) stays in the oscillator scale rather than the price axis.
pub fn eval_nested_ohlcv(
    outer_name: &str,
    outer_options: &[Real],
    inner_name: &str,
    inner_options: &[Real],
    inner_output_index: usize,
    ohlcv: &OhlcvView<'_>,
) -> Result<AlignedFrame, IndicatorError> {
    let outer = registry::find(outer_name).ok_or_else(|| IndicatorError::UnknownIndicator {
        name: outer_name.to_string(),
    })?;
    if !outer.metadata().supports_single_series() {
        return Err(IndicatorError::NotSingleSeries {
            indicator: outer.metadata().name,
        });
    }
    let upstream = eval_ohlcv(inner_name, ohlcv, inner_options)?;
    let upstream_col = upstream
        .columns
        .get(inner_output_index)
        .or_else(|| upstream.columns.first())
        .ok_or(IndicatorError::InternalInvariant {
            indicator: upstream.indicator,
            reason: "upstream indicator produced no output columns",
        })?;
    let mut nested = eval_series_indicator(outer, upstream_col.as_slice(), outer_options)?;
    nested.is_overlay = upstream.is_overlay;
    Ok(nested)
}

/// Borrowed view into an [`IndicatorWorkspace`]'s most recent evaluation result.
#[derive(Debug, Clone, Copy)]
pub struct WorkspaceView<'a> {
    /// Evaluated indicator registry name.
    pub indicator: &'static str,
    /// Number of aligned rows.
    pub input_len: usize,
    /// Leading warmup row count.
    pub lookback: usize,
    output_names: &'static [&'static str],
    bufs: &'a [Vec<Real>],
    out_count: usize,
}

impl<'a> WorkspaceView<'a> {
    /// Number of output columns produced.
    #[inline]
    pub fn column_count(&self) -> usize {
        self.out_count
    }

    /// Borrow output column `index` as a NaN-aligned slice of length `input_len`.
    #[inline]
    pub fn column_slice(&self, index: usize) -> Option<&'a [Real]> {
        if index >= self.out_count {
            return None;
        }
        Some(&self.bufs[index][..self.input_len])
    }

    /// Borrow an output column by metadata name.
    pub fn column_by_name(&self, name: &str) -> Option<&'a [Real]> {
        let idx = self.output_names.iter().position(|&n| n == name)?;
        self.column_slice(idx)
    }

    /// Borrow the first output column (or `&[]`).
    #[inline]
    pub fn primary(&self) -> &'a [Real] {
        self.column_slice(0).unwrap_or(&[])
    }
}

/// Reusable allocation-amortized batch evaluation workspace for backtest loops and sweeps.
///
/// After the first call sizes the internal buffers, subsequent calls with `<=` bar counts and
/// `<=` output widths perform zero heap allocations.
#[derive(Debug, Default, Clone)]
pub struct IndicatorWorkspace {
    bufs: Vec<Vec<Real>>,
    scratch: Vec<Real>,
}

impl IndicatorWorkspace {
    /// Create an empty reusable workspace.
    pub fn new() -> Self {
        Self::default()
    }

    /// Pre-allocate buffers for `max_outputs` columns of `capacity` bars.
    pub fn with_capacity(max_outputs: usize, capacity: usize) -> Self {
        Self {
            bufs: (0..max_outputs)
                .map(|_| vec![Real::NAN; capacity])
                .collect(),
            scratch: Vec::with_capacity(capacity),
        }
    }

    fn ensure_shape(&mut self, out_count: usize, len: usize) {
        if self.bufs.len() < out_count {
            self.bufs.resize_with(out_count, Vec::new);
        }
        for buf in self.bufs.iter_mut().take(out_count) {
            if buf.len() < len {
                buf.resize(len, Real::NAN);
            }
        }
    }

    /// Evaluate an indicator on an [`OhlcvView`] reusing internal buffers.
    pub fn eval_ohlcv<'a>(
        &'a mut self,
        indicator: &dyn Indicator,
        ohlcv: &OhlcvView<'_>,
        options: &[Real],
    ) -> Result<WorkspaceView<'a>, IndicatorError> {
        let meta = indicator.metadata();
        let out_count = meta.output_names.len();
        let (slots, count) = meta.input_slots();
        let mut bound: [&[Real]; MAX_INDICATOR_INPUTS] = [&[]; MAX_INDICATOR_INPUTS];
        let (bound_count, input_len) = ohlcv.bind_slots(meta.name, &slots[..count], &mut bound)?;
        self.ensure_shape(out_count, input_len);

        let lookback = {
            let mut slices: Vec<&mut [Real]> = self
                .bufs
                .iter_mut()
                .take(out_count)
                .map(|b| &mut b[..input_len])
                .collect();
            eval_into(indicator, &bound[..bound_count], options, &mut slices)?
        };

        Ok(WorkspaceView {
            indicator: meta.name,
            input_len,
            lookback,
            output_names: meta.output_names,
            bufs: &self.bufs,
            out_count,
        })
    }

    /// Evaluate a single-series indicator (handling leading NaN warmup) reusing internal buffers.
    pub fn eval_series<'a>(
        &'a mut self,
        indicator: &dyn Indicator,
        series: &[Real],
        options: &[Real],
    ) -> Result<WorkspaceView<'a>, IndicatorError> {
        let meta = indicator.metadata();
        let out_count = meta.output_names.len();
        let input_len = series.len();
        self.ensure_shape(out_count, input_len);

        let lookback = {
            let mut slices: Vec<&mut [Real]> = self
                .bufs
                .iter_mut()
                .take(out_count)
                .map(|b| &mut b[..input_len])
                .collect();
            eval_series_into(
                indicator,
                series,
                options,
                &mut slices,
                Some(&mut self.scratch),
            )?
        };

        Ok(WorkspaceView {
            indicator: meta.name,
            input_len,
            lookback,
            output_names: meta.output_names,
            bufs: &self.bufs,
            out_count,
        })
    }
}

fn validate_aligned_inputs(
    indicator: &'static str,
    expected_count: usize,
    inputs: &[&[Real]],
) -> Result<usize, IndicatorError> {
    if inputs.len() != expected_count {
        return Err(IndicatorError::WrongInputCount {
            indicator,
            expected: expected_count,
            actual: inputs.len(),
        });
    }
    let Some(first) = inputs.first() else {
        return Ok(0);
    };
    let expected_len = first.len();
    for (idx, series) in inputs.iter().enumerate().skip(1) {
        if series.len() != expected_len {
            return Err(IndicatorError::InputLengthMismatch {
                indicator,
                expected: expected_len,
                actual: series.len(),
                input_index: idx,
            });
        }
    }
    Ok(expected_len)
}
