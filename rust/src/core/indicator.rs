//! Core indicator traits and metadata.

use crate::catalog;
use crate::core::error::IndicatorError;
use crate::core::types::{
    IndicatorCategory, InputSlot, OutputSpec, ParamSpec, Real, MAX_INDICATOR_INPUTS,
    MAX_INDICATOR_OUTPUTS,
};

/// Static description of an indicator's public shape.
#[derive(Debug, Clone, Copy)]
pub struct IndicatorMetadata {
    /// Short registry name used by [`crate::registry::find`].
    pub name: &'static str,
    /// Human-readable name suitable for UIs and logs.
    pub full_name: &'static str,
    /// Coarse category used for grouping and discovery.
    pub category: IndicatorCategory,
    /// Expected input series names in call order.
    pub input_names: &'static [&'static str],
    /// Expected option names in call order.
    pub option_names: &'static [&'static str],
    /// Output series names in call order.
    pub output_names: &'static [&'static str],
}

impl IndicatorMetadata {
    /// Returns `true` if this indicator overlays on the primary price axis by default.
    #[inline]
    pub const fn is_overlay(&self) -> bool {
        matches!(self.category, IndicatorCategory::Overlay)
    }

    /// Resolve typed [`InputSlot`]s without heap allocation.
    #[inline]
    pub fn input_slots(&self) -> ([InputSlot; MAX_INDICATOR_INPUTS], usize) {
        catalog::input_slots_for(self)
    }

    /// Returns `true` if all input slots can be bound automatically from an [`crate::OhlcvView`].
    #[inline]
    pub fn supports_ohlcv(&self) -> bool {
        let (slots, count) = self.input_slots();
        slots[..count].iter().all(|slot| slot.is_ohlcv_bindable())
    }

    /// Returns `true` if this indicator takes a single numeric series and supports indicator nesting.
    #[inline]
    pub fn supports_single_series(&self) -> bool {
        let (slots, count) = self.input_slots();
        count == 1 && matches!(slots[0], InputSlot::Real | InputSlot::Close)
    }

    /// Return typed parameter specifications (including valid defaults and UI bounds).
    #[inline]
    pub fn param_specs(&self) -> &'static [ParamSpec] {
        catalog::param_specs_for(self)
    }

    /// Build the standard valid default parameter vector for this indicator.
    #[inline]
    pub fn default_options(&self) -> Vec<Real> {
        catalog::default_options_for(self)
    }

    /// Return typed output specifications including recommended chart plot styles.
    #[inline]
    pub fn output_specs(&self) -> Vec<OutputSpec> {
        catalog::output_specs_for(self)
    }
}

/// Batch indicator interface.
///
/// Batch methods return owned output series by default. Use [`Indicator::run_in_place`]
/// when you want to supply the output buffers yourself.
pub trait Indicator: Sync {
    /// Return static metadata for this indicator.
    fn metadata(&self) -> &'static IndicatorMetadata;

    /// Return the number of leading samples required before the first output is ready.
    fn lookback(&self, options: &[Real]) -> Result<usize, IndicatorError>;

    /// Compute all output series for the provided inputs and options.
    ///
    /// `inputs` contains one slice per input series, each aligned by index. `options`
    /// contains the indicator-specific parameters in metadata order. The returned value
    /// owns all computed output series.
    fn run(&self, inputs: &[&[Real]], options: &[Real]) -> Result<Vec<Vec<Real>>, IndicatorError>;

    /// Compute a single-output indicator and return that output series.
    ///
    /// This is a convenience wrapper around [`Indicator::run`] for indicators with one
    /// output series. It still allocates owned output data.
    fn run_single(
        &self,
        inputs: &[&[Real]],
        options: &[Real],
    ) -> Result<Vec<Real>, IndicatorError> {
        let metadata = self.metadata();
        validate_single_output(metadata)?;
        let mut computed = self.run(inputs, options)?;
        validate_computed_outputs(metadata, &computed)?;
        Ok(computed.pop().unwrap_or_default())
    }

    /// Compute the indicator and copy results into caller-provided output buffers.
    ///
    /// The output slice count must match the indicator metadata. Each output buffer must
    /// be large enough for the produced values. This path avoids allocating a fresh
    /// `Vec<Vec<Real>>`, but it still computes the batch output internally.
    fn run_in_place(
        &self,
        inputs: &[&[Real]],
        options: &[Real],
        outputs: &mut [&mut [Real]],
    ) -> Result<usize, IndicatorError> {
        let metadata = self.metadata();
        let computed = self.run(inputs, options)?;
        validate_output_slices(metadata, outputs, metadata.output_names.len())?;
        validate_computed_outputs(metadata, &computed)?;
        for (output_index, values) in computed.iter().enumerate() {
            ensure_output_len(
                metadata,
                outputs[output_index].len(),
                values.len(),
                output_index,
            )?;
            outputs[output_index][..values.len()].copy_from_slice(values);
        }
        Ok(computed.first().map_or(0, Vec::len))
    }

    /// Create a stateful stream implementation when the indicator supports one.
    ///
    /// Indicators that do not provide incremental streaming return `Ok(None)`.
    fn create_stream(
        &self,
        options: &[Real],
    ) -> Result<Option<Box<dyn IndicatorStream>>, IndicatorError> {
        let _ = options;
        Ok(None)
    }
}

/// Object-safe cloning helper for boxed [`IndicatorStream`] instances.
pub trait IndicatorStreamClone {
    /// Clone this stream into a freshly boxed trait object.
    fn clone_box(&self) -> Box<dyn IndicatorStream>;
}

impl<T> IndicatorStreamClone for T
where
    T: 'static + IndicatorStream + Clone,
{
    fn clone_box(&self) -> Box<dyn IndicatorStream> {
        Box::new(self.clone())
    }
}

impl Clone for Box<dyn IndicatorStream> {
    fn clone(&self) -> Self {
        self.clone_box()
    }
}

/// Incremental indicator interface.
///
/// Stream implementations are `Send + Clone` so they can live inside multi-threaded
/// compute hubs and clone cheaply for zero-drift forming-bar previews.
pub trait IndicatorStream: IndicatorStreamClone + Send {
    /// Return static metadata for the stream implementation.
    fn metadata(&self) -> &'static IndicatorMetadata;

    /// Return how many rows or samples have been processed so far.
    fn progress(&self) -> usize;

    /// Feed aligned input columns into the stream and return owned outputs.
    fn feed(&mut self, inputs: &[&[Real]]) -> Result<Vec<Vec<Real>>, IndicatorError>;

    /// Convenience wrapper for single-output streams.
    ///
    /// This is the stream counterpart to [`Indicator::run_single`].
    fn feed_single(&mut self, inputs: &[&[Real]]) -> Result<Vec<Real>, IndicatorError> {
        let metadata = self.metadata();
        validate_single_output(metadata)?;
        let mut computed = self.feed(inputs)?;
        validate_computed_outputs(metadata, &computed)?;
        Ok(computed.pop().unwrap_or_default())
    }

    /// Feed the stream and copy the produced values into caller-provided buffers.
    fn feed_in_place(
        &mut self,
        inputs: &[&[Real]],
        outputs: &mut [&mut [Real]],
    ) -> Result<usize, IndicatorError> {
        let metadata = self.metadata();
        let computed = self.feed(inputs)?;
        validate_output_slices(metadata, outputs, metadata.output_names.len())?;
        validate_computed_outputs(metadata, &computed)?;
        for (output_index, values) in computed.iter().enumerate() {
            ensure_output_len(
                metadata,
                outputs[output_index].len(),
                values.len(),
                output_index,
            )?;
            outputs[output_index][..values.len()].copy_from_slice(values);
        }
        Ok(computed.first().map_or(0, Vec::len))
    }

    /// Advance the stream by a single aligned input row without intermediate heap allocations.
    ///
    /// `inputs` must match `metadata().input_names.len()` and `out` must have at least
    /// `metadata().output_names.len()` slots. Returns `Ok(true)` when a new output row
    /// was written to `out[..output_count]`, or `Ok(false)` during warmup.
    fn step(&mut self, inputs: &[Real], out: &mut [Real]) -> Result<bool, IndicatorError> {
        let metadata = self.metadata();
        let input_count = metadata.input_names.len();
        if inputs.len() != input_count {
            return Err(IndicatorError::WrongInputCount {
                indicator: metadata.name,
                expected: input_count,
                actual: inputs.len(),
            });
        }
        let output_count = metadata.output_names.len();
        if out.len() < output_count {
            return Err(IndicatorError::OutputTooSmall {
                indicator: metadata.name,
                output_index: 0,
                expected: output_count,
                actual: out.len(),
            });
        }

        let mut input_slices: [&[Real]; MAX_INDICATOR_INPUTS] = [&[]; MAX_INDICATOR_INPUTS];
        for (idx, value) in inputs.iter().enumerate() {
            input_slices[idx] = std::slice::from_ref(value);
        }

        let produced = match output_count {
            1 => {
                let (o0, _) = out.split_at_mut(1);
                self.feed_in_place(&input_slices[..input_count], &mut [o0])?
            }
            2 => {
                let (o0, rest) = out.split_at_mut(1);
                let (o1, _) = rest.split_at_mut(1);
                self.feed_in_place(&input_slices[..input_count], &mut [o0, o1])?
            }
            3 => {
                let (o0, rest) = out.split_at_mut(1);
                let (o1, rest) = rest.split_at_mut(1);
                let (o2, _) = rest.split_at_mut(1);
                self.feed_in_place(&input_slices[..input_count], &mut [o0, o1, o2])?
            }
            4 => {
                let (o0, rest) = out.split_at_mut(1);
                let (o1, rest) = rest.split_at_mut(1);
                let (o2, rest) = rest.split_at_mut(1);
                let (o3, _) = rest.split_at_mut(1);
                self.feed_in_place(&input_slices[..input_count], &mut [o0, o1, o2, o3])?
            }
            _ => {
                let _ = MAX_INDICATOR_OUTPUTS;
                return Err(IndicatorError::InternalInvariant {
                    indicator: metadata.name,
                    reason: "indicator output count exceeds MAX_INDICATOR_OUTPUTS",
                });
            }
        };

        match produced {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(IndicatorError::InternalInvariant {
                indicator: metadata.name,
                reason: "single-sample step produced more than one output row",
            }),
        }
    }
}

/// Return the number of output rows produced for a given input length and lookback.
pub fn output_len_for_input(input_len: usize, lookback: usize) -> usize {
    input_len.saturating_sub(lookback)
}

/// Validate that the caller provided the expected number of output buffers.
pub fn validate_output_slices(
    metadata: &IndicatorMetadata,
    outputs: &[&mut [Real]],
    expected: usize,
) -> Result<(), IndicatorError> {
    if outputs.len() != expected {
        return Err(IndicatorError::WrongOutputCount {
            indicator: metadata.name,
            expected,
            actual: outputs.len(),
        });
    }
    Ok(())
}

/// Validate that the indicator is single-output before using a single-output helper.
pub fn validate_single_output(metadata: &IndicatorMetadata) -> Result<(), IndicatorError> {
    if metadata.output_names.len() != 1 {
        return Err(IndicatorError::WrongOutputCount {
            indicator: metadata.name,
            expected: 1,
            actual: metadata.output_names.len(),
        });
    }
    Ok(())
}

/// Validate that the computed output shape matches the indicator metadata.
pub fn validate_computed_outputs(
    metadata: &IndicatorMetadata,
    computed: &[Vec<Real>],
) -> Result<(), IndicatorError> {
    let expected = metadata.output_names.len();
    if computed.len() != expected {
        return Err(IndicatorError::InternalInvariant {
            indicator: metadata.name,
            reason: "indicator returned an unexpected number of output series",
        });
    }
    Ok(())
}

/// Validate that an output buffer is large enough for the computed values.
pub fn ensure_output_len(
    metadata: &IndicatorMetadata,
    actual: usize,
    expected: usize,
    output_index: usize,
) -> Result<(), IndicatorError> {
    if actual < expected {
        return Err(IndicatorError::OutputTooSmall {
            indicator: metadata.name,
            output_index,
            expected,
            actual,
        });
    }
    Ok(())
}
