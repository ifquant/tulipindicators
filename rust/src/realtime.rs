//! `Send + Clone` realtime indicator engine with zero-drift forming-bar preview
//! and composable indicator-on-indicator chaining.
//!
//! Every built-in indicator in the registry provides a `Send + Clone` [`IndicatorStream`].
//! [`RealtimeEngine`] wraps that stream with:
//!
//! - Single-pass historical seeding ([`RealtimeEngine::seed_ohlcv`],
//!   [`RealtimeEngine::seed_series`], [`RealtimeEngine::seed_inputs`]) that warms the
//!   stream directly into a NaN-aligned [`AlignedFrame`].
//! - Zero-allocation closed-bar updates ([`RealtimeEngine::commit_bar`],
//!   [`RealtimeEngine::commit_value`], [`RealtimeEngine::commit_inputs`]).
//! - Zero-drift forming-bar previews ([`RealtimeEngine::preview_bar`],
//!   [`RealtimeEngine::preview_value`], [`RealtimeEngine::preview_inputs`]) that evaluate
//!   intrabar ticks against a cloned stream without mutating closed-bar state.
//! - Multi-stage chaining ([`ChainedRealtime`]) such as `SMA(RSI(14), 5)` with both
//!   closed-bar commits and forming-bar previews.

use crate::batch::{AlignedColumn, AlignedFrame};
use crate::catalog;
use crate::core::error::IndicatorError;
use crate::core::indicator::{Indicator, IndicatorMetadata, IndicatorStream};
use crate::core::types::{
    BarSample, InputSlot, OhlcvView, Real, MAX_INDICATOR_INPUTS, MAX_INDICATOR_OUTPUTS,
};
use crate::registry;

/// Incremental realtime indicator engine (`Send + Clone`) with forming-bar preview.
#[derive(Clone)]
pub struct RealtimeEngine {
    indicator: &'static dyn Indicator,
    metadata: &'static IndicatorMetadata,
    options: Vec<Real>,
    slots: [InputSlot; MAX_INDICATOR_INPUTS],
    slot_count: usize,
    lookback: usize,
    stream: Box<dyn IndicatorStream>,
    latest: [Real; MAX_INDICATOR_OUTPUTS],
    has_latest: bool,
    total_count: usize,
}

impl RealtimeEngine {
    /// Create a realtime engine for a static indicator handle and options.
    pub fn new(
        indicator: &'static dyn Indicator,
        options: &[Real],
    ) -> Result<Self, IndicatorError> {
        let metadata = indicator.metadata();
        let lookback = indicator.lookback(options)?;
        let stream = build_stream(indicator, options)?;
        let (slots, slot_count) = metadata.input_slots();
        Ok(Self {
            indicator,
            metadata,
            options: options.to_vec(),
            slots,
            slot_count,
            lookback,
            stream,
            latest: [Real::NAN; MAX_INDICATOR_OUTPUTS],
            has_latest: false,
            total_count: 0,
        })
    }

    /// Create a realtime engine by registry name (e.g. `"ema"`, `"kdj"`, `"macd"`).
    pub fn from_name(name: &str, options: &[Real]) -> Result<Self, IndicatorError> {
        let indicator = registry::find(name).ok_or_else(|| IndicatorError::UnknownIndicator {
            name: name.to_string(),
        })?;
        Self::new(indicator, options)
    }

    /// Static metadata of the underlying indicator.
    #[inline]
    pub fn metadata(&self) -> &'static IndicatorMetadata {
        self.metadata
    }

    /// Options configured for this engine.
    #[inline]
    pub fn options(&self) -> &[Real] {
        &self.options
    }

    /// Number of leading samples required before the first output value is emitted.
    #[inline]
    pub fn lookback(&self) -> usize {
        self.lookback
    }

    /// Number of output series produced per sample.
    #[inline]
    pub fn output_count(&self) -> usize {
        self.metadata.output_names.len()
    }

    /// Total number of samples committed or seeded so far.
    #[inline]
    pub fn count(&self) -> usize {
        self.total_count
    }

    /// Returns `true` once at least one committed output row has been produced.
    #[inline]
    pub fn is_ready(&self) -> bool {
        self.has_latest
    }

    /// Return the latest committed output row, or `None` while still warming up.
    #[inline]
    pub fn latest(&self) -> Option<&[Real]> {
        self.has_latest
            .then_some(&self.latest[..self.output_count()])
    }

    /// Reset all streaming progress and latest outputs back to a clean state.
    pub fn reset(&mut self) -> Result<(), IndicatorError> {
        self.stream = build_stream(self.indicator, &self.options)?;
        self.latest = [Real::NAN; MAX_INDICATOR_OUTPUTS];
        self.has_latest = false;
        self.total_count = 0;
        Ok(())
    }

    /// Seed the engine from aligned raw input slices in a single pass and return
    /// the corresponding NaN-aligned [`AlignedFrame`].
    ///
    /// Reseeding is atomic: if validation fails, existing state is preserved.
    pub fn seed_inputs(&mut self, inputs: &[&[Real]]) -> Result<AlignedFrame, IndicatorError> {
        let expected_inputs = self.metadata.input_names.len();
        if inputs.len() != expected_inputs {
            return Err(IndicatorError::WrongInputCount {
                indicator: self.metadata.name,
                expected: expected_inputs,
                actual: inputs.len(),
            });
        }
        let input_len = inputs.first().map_or(0, |slice| slice.len());
        for (idx, slice) in inputs.iter().enumerate().skip(1) {
            if slice.len() != input_len {
                return Err(IndicatorError::InputLengthMismatch {
                    indicator: self.metadata.name,
                    expected: input_len,
                    actual: slice.len(),
                    input_index: idx,
                });
            }
        }

        let mut fresh_stream = build_stream(self.indicator, &self.options)?;
        let out_specs = catalog::output_specs_for(self.metadata);
        let mut columns: Vec<AlignedColumn> = out_specs
            .into_iter()
            .map(|spec| AlignedColumn {
                name: spec.name,
                plot: spec.plot,
                values: vec![Real::NAN; input_len],
            })
            .collect();

        let warmup = self.lookback.min(input_len);
        let written = {
            let mut full_slices: Vec<&mut [Real]> = columns
                .iter_mut()
                .map(|col| col.values.as_mut_slice())
                .collect();
            fresh_stream.feed_in_place(inputs, &mut full_slices)?
        };
        if warmup > 0 {
            for col in &mut columns {
                if written > 0 {
                    col.values.copy_within(0..written, warmup);
                }
                col.values[..warmup].fill(Real::NAN);
            }
        }

        let mut latest = [Real::NAN; MAX_INDICATOR_OUTPUTS];
        let has_latest = written > 0;
        if has_latest {
            let last_idx = warmup + written - 1;
            for (idx, col) in columns.iter().enumerate() {
                latest[idx] = col.values[last_idx];
            }
        }

        self.stream = fresh_stream;
        self.latest = latest;
        self.has_latest = has_latest;
        self.total_count = input_len;

        Ok(AlignedFrame {
            indicator: self.metadata.name,
            is_overlay: self.metadata.is_overlay(),
            input_len,
            lookback: warmup,
            columns,
        })
    }

    /// Seed the engine from a zero-copy [`OhlcvView`] in a single pass and return
    /// the corresponding NaN-aligned [`AlignedFrame`].
    pub fn seed_ohlcv(&mut self, ohlcv: &OhlcvView<'_>) -> Result<AlignedFrame, IndicatorError> {
        let mut bound: [&[Real]; MAX_INDICATOR_INPUTS] = [&[]; MAX_INDICATOR_INPUTS];
        let (bound_count, _) = ohlcv.bind_slots(
            self.metadata.name,
            &self.slots[..self.slot_count],
            &mut bound,
        )?;
        self.seed_inputs(&bound[..bound_count])
    }

    /// Seed a single-series indicator from a slice that may have a leading `NaN` warmup prefix.
    ///
    /// Leading non-finite values are preserved as `Real::NAN` in the returned [`AlignedFrame`]
    /// and skipped before feeding the underlying stream, matching [`crate::eval_series`].
    pub fn seed_series(&mut self, series: &[Real]) -> Result<AlignedFrame, IndicatorError> {
        if !self.metadata.supports_single_series() {
            return Err(IndicatorError::NotSingleSeries {
                indicator: self.metadata.name,
            });
        }

        let input_len = series.len();
        let leading_nans = series.iter().take_while(|v| !v.is_finite()).count();
        let valid_tail = &series[leading_nans..];
        let mut fresh_stream = build_stream(self.indicator, &self.options)?;

        let out_specs = catalog::output_specs_for(self.metadata);
        let mut columns: Vec<AlignedColumn> = out_specs
            .into_iter()
            .map(|spec| AlignedColumn {
                name: spec.name,
                plot: spec.plot,
                values: vec![Real::NAN; input_len],
            })
            .collect();

        let effective_lookback = leading_nans.saturating_add(self.lookback).min(input_len);
        let written = if !valid_tail.is_empty() {
            let mut valid_slices: Vec<&mut [Real]> = columns
                .iter_mut()
                .map(|col| &mut col.values[leading_nans..input_len])
                .collect();
            fresh_stream.feed_in_place(&[valid_tail], &mut valid_slices)?
        } else {
            0
        };
        if effective_lookback > leading_nans {
            for col in &mut columns {
                if written > 0 {
                    col.values
                        .copy_within(leading_nans..(leading_nans + written), effective_lookback);
                }
                col.values[leading_nans..effective_lookback].fill(Real::NAN);
            }
        }

        let mut latest = [Real::NAN; MAX_INDICATOR_OUTPUTS];
        let has_latest = written > 0;
        if has_latest {
            let last_idx = effective_lookback + written - 1;
            for (idx, col) in columns.iter().enumerate() {
                latest[idx] = col.values[last_idx];
            }
        }

        self.stream = fresh_stream;
        self.latest = latest;
        self.has_latest = has_latest;
        self.total_count = input_len;

        Ok(AlignedFrame {
            indicator: self.metadata.name,
            is_overlay: self.metadata.is_overlay(),
            input_len,
            lookback: effective_lookback,
            columns,
        })
    }

    /// Commit one finalized input row, advancing internal streaming state.
    ///
    /// Writes outputs into `out[..output_count()]` and returns `Ok(true)` once ready,
    /// or `Ok(false)` during warmup.
    pub fn commit_inputs(
        &mut self,
        inputs: &[Real],
        out: &mut [Real],
    ) -> Result<bool, IndicatorError> {
        let ready = self.stream.step(inputs, out)?;
        self.total_count += 1;
        if ready {
            let count = self.output_count();
            self.latest[..count].copy_from_slice(&out[..count]);
            self.has_latest = true;
        }
        Ok(ready)
    }

    /// Preview one forming input row without mutating internal streaming state.
    ///
    /// Repeated intrabar ticks can call this method arbitrarily many times with zero drift
    /// on subsequent commits.
    pub fn preview_inputs(
        &self,
        inputs: &[Real],
        out: &mut [Real],
    ) -> Result<bool, IndicatorError> {
        let mut cloned = self.stream.clone();
        cloned.step(inputs, out)
    }

    /// Commit one finalized OHLCV [`BarSample`].
    pub fn commit_bar(&mut self, bar: BarSample, out: &mut [Real]) -> Result<bool, IndicatorError> {
        let mut row = [0.0; MAX_INDICATOR_INPUTS];
        let count = bind_bar_slots(
            self.metadata.name,
            &self.slots[..self.slot_count],
            bar,
            &mut row,
        )?;
        self.commit_inputs(&row[..count], out)
    }

    /// Preview one forming OHLCV [`BarSample`] without mutating closed-bar state.
    pub fn preview_bar(
        &self,
        forming: BarSample,
        out: &mut [Real],
    ) -> Result<bool, IndicatorError> {
        let mut row = [0.0; MAX_INDICATOR_INPUTS];
        let count = bind_bar_slots(
            self.metadata.name,
            &self.slots[..self.slot_count],
            forming,
            &mut row,
        )?;
        self.preview_inputs(&row[..count], out)
    }

    /// Commit one finalized scalar value to a single-series indicator.
    ///
    /// Leading non-finite values before the first finite sample are skipped so chained
    /// streams stay aligned with NaN-padded batch series.
    pub fn commit_value(&mut self, value: Real, out: &mut [Real]) -> Result<bool, IndicatorError> {
        if !self.metadata.supports_single_series() {
            return Err(IndicatorError::NotSingleSeries {
                indicator: self.metadata.name,
            });
        }
        if !value.is_finite() && self.stream.progress() == 0 {
            self.total_count += 1;
            return Ok(false);
        }
        self.commit_inputs(&[value], out)
    }

    /// Preview one forming scalar value on a single-series indicator without mutating state.
    pub fn preview_value(&self, value: Real, out: &mut [Real]) -> Result<bool, IndicatorError> {
        if !self.metadata.supports_single_series() {
            return Err(IndicatorError::NotSingleSeries {
                indicator: self.metadata.name,
            });
        }
        if !value.is_finite() && self.stream.progress() == 0 {
            return Ok(false);
        }
        self.preview_inputs(&[value], out)
    }
}

/// Two-stage chained realtime indicator (e.g. `SMA(RSI(14), 5)`), supporting
/// single-pass seeding, closed-bar commits, and zero-drift forming-bar previews.
#[derive(Clone)]
pub struct ChainedRealtime {
    upstream: RealtimeEngine,
    upstream_output_index: usize,
    downstream: RealtimeEngine,
    is_overlay: bool,
}

impl ChainedRealtime {
    /// Construct a chained realtime engine applying `downstream` to `upstream`'s output column.
    pub fn new(
        downstream_name: &str,
        downstream_options: &[Real],
        upstream_name: &str,
        upstream_options: &[Real],
        upstream_output_index: usize,
    ) -> Result<Self, IndicatorError> {
        let upstream = RealtimeEngine::from_name(upstream_name, upstream_options)?;
        let downstream = RealtimeEngine::from_name(downstream_name, downstream_options)?;
        if !downstream.metadata().supports_single_series() {
            return Err(IndicatorError::NotSingleSeries {
                indicator: downstream.metadata().name,
            });
        }
        if upstream_output_index >= upstream.output_count() {
            return Err(IndicatorError::WrongOutputCount {
                indicator: upstream.metadata().name,
                expected: upstream.output_count(),
                actual: upstream_output_index + 1,
            });
        }
        let is_overlay = upstream.metadata().is_overlay();
        Ok(Self {
            upstream,
            upstream_output_index,
            downstream,
            is_overlay,
        })
    }

    /// Borrow the upstream engine.
    #[inline]
    pub fn upstream(&self) -> &RealtimeEngine {
        &self.upstream
    }

    /// Borrow the downstream engine.
    #[inline]
    pub fn downstream(&self) -> &RealtimeEngine {
        &self.downstream
    }

    /// Whether this chained output overlays on the price axis (inherits upstream `is_overlay`).
    #[inline]
    pub fn is_overlay(&self) -> bool {
        self.is_overlay
    }

    /// Number of output series produced by the downstream stage.
    #[inline]
    pub fn output_count(&self) -> usize {
        self.downstream.output_count()
    }

    /// Latest committed downstream output row, if warmed up.
    #[inline]
    pub fn latest(&self) -> Option<&[Real]> {
        self.downstream.latest()
    }

    /// Reset both upstream and downstream engines.
    pub fn reset(&mut self) -> Result<(), IndicatorError> {
        self.upstream.reset()?;
        self.downstream.reset()?;
        Ok(())
    }

    /// Seed both stages from an [`OhlcvView`] and return the downstream [`AlignedFrame`].
    pub fn seed_ohlcv(&mut self, ohlcv: &OhlcvView<'_>) -> Result<AlignedFrame, IndicatorError> {
        let mut next_up = self.upstream.clone();
        let up_frame = next_up.seed_ohlcv(ohlcv)?;
        let up_col = up_frame.columns.get(self.upstream_output_index).ok_or(
            IndicatorError::WrongOutputCount {
                indicator: next_up.metadata().name,
                expected: up_frame.columns.len(),
                actual: self.upstream_output_index + 1,
            },
        )?;
        let mut next_down = self.downstream.clone();
        let mut down_frame = next_down.seed_series(up_col.as_slice())?;
        down_frame.is_overlay = self.is_overlay;
        self.upstream = next_up;
        self.downstream = next_down;
        Ok(down_frame)
    }

    /// Commit one finalized OHLCV [`BarSample`] through both stages.
    pub fn commit_bar(&mut self, bar: BarSample, out: &mut [Real]) -> Result<bool, IndicatorError> {
        let mut up_out = [Real::NAN; MAX_INDICATOR_OUTPUTS];
        let up_count = self.upstream.output_count();
        if self.upstream.commit_bar(bar, &mut up_out[..up_count])? {
            self.downstream
                .commit_value(up_out[self.upstream_output_index], out)
        } else {
            Ok(false)
        }
    }

    /// Preview one forming OHLCV [`BarSample`] through both stages without mutating state.
    pub fn preview_bar(
        &self,
        forming: BarSample,
        out: &mut [Real],
    ) -> Result<bool, IndicatorError> {
        let mut up_out = [Real::NAN; MAX_INDICATOR_OUTPUTS];
        let up_count = self.upstream.output_count();
        if self
            .upstream
            .preview_bar(forming, &mut up_out[..up_count])?
        {
            self.downstream
                .preview_value(up_out[self.upstream_output_index], out)
        } else {
            Ok(false)
        }
    }
}

fn build_stream(
    indicator: &'static dyn Indicator,
    options: &[Real],
) -> Result<Box<dyn IndicatorStream>, IndicatorError> {
    indicator
        .create_stream(options)?
        .ok_or(IndicatorError::InternalInvariant {
            indicator: indicator.metadata().name,
            reason: "indicator does not implement incremental streaming",
        })
}

fn bind_bar_slots(
    indicator: &'static str,
    slots: &[InputSlot],
    bar: BarSample,
    out: &mut [Real; MAX_INDICATOR_INPUTS],
) -> Result<usize, IndicatorError> {
    for (idx, &slot) in slots.iter().enumerate() {
        out[idx] = bar.slot(slot).ok_or(IndicatorError::UnsupportedInputSlot {
            indicator,
            slot: slot.as_str(),
        })?;
    }
    Ok(slots.len())
}
