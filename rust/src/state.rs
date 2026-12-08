//! Typed bounded-history incremental indicator state trait and helpers.
//!
//! For dynamic/runtime-selected indicators, zero-allocation single-bar commits, and
//! forming-bar previews across all 153 indicators, use [`crate::RealtimeEngine`] and
//! [`crate::ChainedRealtime`] in [`crate::realtime`].

use crate::core::error::IndicatorError;

/// Bounded history wrapper for typed incremental indicator states (e.g. [`crate::RsiState`]).
///
/// Implementations store recent outputs and expose indexed access through
/// [`IndicatorState::latest`] and [`IndicatorState::get`].
pub trait IndicatorState {
    /// Per-sample input type accepted by [`IndicatorState::update`].
    type Input;
    /// Output row type returned by this state.
    type Output: Clone;

    /// Seed the state by replaying a slice of inputs.
    ///
    /// The default implementation forwards each item to [`IndicatorState::update`].
    fn seed(&mut self, input: &[Self::Input]) -> Result<usize, IndicatorError>
    where
        Self::Input: Copy,
    {
        let mut produced = 0usize;
        for &sample in input {
            if self.update(sample).is_some() {
                produced += 1;
            }
        }
        Ok(produced)
    }

    /// Update the state with one new input sample.
    fn update(&mut self, input: Self::Input) -> Option<Self::Output>;
    /// Return the most recently produced output, if any.
    fn latest(&self) -> Option<Self::Output>;
    /// Return an older output by offset from the latest item.
    fn get(&self, index_from_latest: usize) -> Option<Self::Output>;
    /// Return the number of stored outputs.
    fn len(&self) -> usize;
    /// Return the fixed history capacity for this state.
    fn history_capacity(&self) -> usize;
    /// Clear any stored history and internal progress.
    fn reset(&mut self);

    /// Return `true` when no outputs have been produced yet.
    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Return `true` after the state has produced at least one output.
    fn is_ready(&self) -> bool {
        self.latest().is_some()
    }
}

/// Fixed-capacity ring buffer used by typed [`IndicatorState`] implementations.
#[derive(Debug, Clone)]
pub(crate) struct RingHistory<T: Clone> {
    buf: Vec<T>,
    capacity: usize,
    head: usize,
}

impl<T: Clone> RingHistory<T> {
    pub(crate) fn new(capacity: usize) -> Self {
        Self {
            buf: Vec::with_capacity(capacity),
            capacity,
            head: 0,
        }
    }

    pub(crate) fn push(&mut self, value: T) {
        if self.buf.len() < self.capacity {
            self.buf.push(value);
            self.head = self.buf.len() - 1;
        } else {
            self.head = (self.head + 1) % self.capacity;
            self.buf[self.head] = value;
        }
    }

    pub(crate) fn latest(&self) -> Option<&T> {
        if self.buf.is_empty() {
            None
        } else {
            Some(&self.buf[self.head])
        }
    }

    pub(crate) fn get(&self, index_from_latest: usize) -> Option<&T> {
        if index_from_latest >= self.buf.len() {
            return None;
        }

        if self.buf.len() < self.capacity {
            let idx = self.buf.len() - 1 - index_from_latest;
            Some(&self.buf[idx])
        } else {
            let idx = (self.head + self.capacity - index_from_latest) % self.capacity;
            Some(&self.buf[idx])
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.buf.len()
    }

    pub(crate) fn capacity(&self) -> usize {
        self.capacity
    }

    pub(crate) fn clear(&mut self) {
        self.buf.clear();
        self.head = 0;
    }
}

/// Validate the requested history capacity.
///
/// The capacity must be greater than zero because incremental state needs at least one
/// slot to retain the most recent output row.
pub(crate) fn validate_history_capacity(
    indicator: &'static str,
    history_capacity: usize,
) -> Result<(), IndicatorError> {
    if history_capacity == 0 {
        return Err(IndicatorError::InvalidOption {
            indicator,
            option: "history_capacity",
            value: 0.0,
            reason: "must be greater than zero",
        });
    }
    Ok(())
}
