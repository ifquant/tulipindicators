//! Realtime row-aligned state updates.
//!
//! [`DynamicIndicatorState`] is optimized around produced indicator rows: warmup
//! updates return `None`. Alpha2's chart, stats, and strategy consumers also need the
//! original input row index, so this wrapper turns each input row into an
//! [`IndicatorUpdate`] that says whether a value became valid at that row.

use crate::core::error::IndicatorError;
use crate::core::indicator::{Indicator, IndicatorMetadata};
use crate::core::types::Real;
use crate::frame::{run_aligned, IndicatorFrame};
use crate::registry;
use crate::state::DynamicIndicatorState;

/// One realtime update aligned to an input row index.
#[derive(Debug, Clone, PartialEq)]
pub struct IndicatorUpdate {
    /// Zero-based row index in the full input stream.
    pub row_index: usize,
    /// Output-width values for this row. Warmup rows use `0.0` placeholders.
    pub values: Vec<Real>,
    /// `true` when this row produced a complete indicator output.
    pub valid: bool,
}

/// Runtime-selected indicator state that also tracks row alignment.
pub struct DynamicIndicatorFrameState {
    indicator: &'static dyn Indicator,
    options: Vec<Real>,
    state: DynamicIndicatorState,
    row_count: usize,
}

impl DynamicIndicatorFrameState {
    /// Create a row-aligned dynamic state from a static indicator handle.
    pub fn new(
        indicator: &'static dyn Indicator,
        options: &[Real],
        history_capacity: usize,
    ) -> Result<Self, IndicatorError> {
        let state = DynamicIndicatorState::new(indicator, options, history_capacity)?;

        Ok(Self {
            indicator,
            options: options.to_vec(),
            state,
            row_count: 0,
        })
    }

    /// Create a row-aligned dynamic state from the registry.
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

    /// Return static metadata for the wrapped indicator.
    pub fn metadata(&self) -> &'static IndicatorMetadata {
        self.state.metadata()
    }

    /// Return the number of input rows consumed by this wrapper.
    pub fn row_count(&self) -> usize {
        self.row_count
    }

    /// Return the number of retained valid output rows.
    pub fn len(&self) -> usize {
        self.state.len()
    }

    /// Return `true` when no valid output rows are currently retained.
    pub fn is_empty(&self) -> bool {
        self.state.is_empty()
    }

    /// Return the latest valid output as a borrowed slice.
    pub fn latest_ref(&self) -> Option<&[Real]> {
        self.state.latest_ref()
    }

    /// Seed from aligned input columns and return the matching row-aligned frame.
    ///
    /// The batch frame is produced with the same indicator/options as the dynamic
    /// state. The wrapper swaps in the seeded state only after both the frame and the
    /// state seed successfully, keeping failed reseeds from corrupting live progress.
    pub fn seed_columns(&mut self, inputs: &[&[Real]]) -> Result<IndicatorFrame, IndicatorError> {
        let frame = run_aligned(self.indicator, inputs, &self.options)?;
        let mut seeded = DynamicIndicatorState::new(
            self.indicator,
            &self.options,
            self.state.history_capacity(),
        )?;
        seeded.seed_columns(inputs)?;

        self.state = seeded;
        self.row_count = frame.input_len;
        Ok(frame)
    }

    /// Consume one input row and return a row-indexed update.
    pub fn update(&mut self, input: &[Real]) -> Result<IndicatorUpdate, IndicatorError> {
        let row_index = self.row_count;
        let produced = self.state.update(input)?;
        self.row_count += 1;

        Ok(match produced {
            Some(values) => IndicatorUpdate {
                row_index,
                values,
                valid: true,
            },
            None => IndicatorUpdate {
                row_index,
                values: vec![0.0; self.metadata().output_names.len()],
                valid: false,
            },
        })
    }

    /// Clear all progress and rebuild the wrapped dynamic state.
    pub fn reset(&mut self) -> Result<(), IndicatorError> {
        self.state.reset()?;
        self.row_count = 0;
        Ok(())
    }
}
