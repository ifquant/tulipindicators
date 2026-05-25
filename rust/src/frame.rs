//! Row-aligned indicator frames for chart, statistics, and strategy consumers.
//!
//! Tulip-style indicators naturally return "short" output series: a 3-period SMA
//! over 5 input rows returns only 3 values because the first two rows are warmup.
//! Alpha2 needs a row-aligned shape instead, so every output column in this module
//! has the same length as the input and carries a `valid` mask for warmup rows.

use crate::core::error::IndicatorError;
use crate::core::indicator::{
    output_len_for_input, validate_computed_outputs, Indicator, IndicatorMetadata,
};
use crate::core::types::Real;
use crate::registry;

/// One output column aligned to the original input row index.
#[derive(Debug, Clone, PartialEq)]
pub struct IndicatorColumn {
    /// Output name from [`IndicatorMetadata::output_names`].
    pub name: &'static str,
    /// Values aligned to input rows. Warmup rows use `0.0` and must be read with `valid`.
    pub values: Vec<Real>,
    /// `true` only where the indicator had enough history to produce a real value.
    pub valid: Vec<bool>,
}

/// A complete row-aligned result for one indicator run.
#[derive(Debug, Clone, PartialEq)]
pub struct IndicatorFrame {
    /// Registry name of the indicator that produced this frame.
    pub indicator: &'static str,
    /// Number of input rows used for the run.
    pub input_len: usize,
    /// Number of leading warmup rows before the first valid output.
    pub lookback: usize,
    /// One aligned column per indicator output.
    pub columns: Vec<IndicatorColumn>,
}

impl IndicatorFrame {
    /// Convert Tulip-style short outputs into input-length-aligned columns.
    ///
    /// This function is the narrow boundary between the existing hot kernels and the
    /// future alpha2 data flow. It validates the implementation output shape first,
    /// then places each short value at `lookback + short_index` and marks that row as
    /// valid.
    pub fn from_short_outputs(
        metadata: &'static IndicatorMetadata,
        input_len: usize,
        lookback: usize,
        outputs: Vec<Vec<Real>>,
    ) -> Result<Self, IndicatorError> {
        validate_computed_outputs(metadata, &outputs)?;
        let output_len = output_len_for_input(input_len, lookback);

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

                IndicatorColumn {
                    name,
                    values,
                    valid,
                }
            })
            .collect();

        Ok(Self {
            indicator: metadata.name,
            input_len,
            lookback,
            columns,
        })
    }

    /// Return an output column by metadata output name.
    pub fn column(&self, name: &str) -> Option<&IndicatorColumn> {
        self.columns.iter().find(|column| column.name == name)
    }
}

/// Run an indicator and return row-aligned outputs.
///
/// The underlying indicator still receives ordinary slices. This keeps the hot path
/// simple while giving higher-level consumers a stable matrix-like shape.
pub fn run_aligned<I: Indicator + ?Sized>(
    indicator: &I,
    inputs: &[&[Real]],
    options: &[Real],
) -> Result<IndicatorFrame, IndicatorError> {
    let metadata = indicator.metadata();
    let input_len = validate_aligned_input_len(metadata, inputs)?;
    let lookback = indicator.lookback(options)?;
    let outputs = indicator.run(inputs, options)?;
    IndicatorFrame::from_short_outputs(metadata, input_len, lookback, outputs)
}

/// Run an indicator by registry name and return row-aligned outputs.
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

/// Validate that all input columns are present and share the same row count.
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
