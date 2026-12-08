//! Exponential Moving Average.
//!
//! Input is one `real` series with a single `period` option. EMA has no
//! lookback, so the batch and stream APIs emit one `ema` value per input sample
//! after seeding from the first observation. `Ema::state` wraps the same typed
//! `Real -> Real` flow in a bounded history buffer. The batch kernel keeps the
//! hot path in a tight pointer walk to avoid extra bounds checks.

use crate::core::error::IndicatorError;
use crate::core::indicator::{
    ensure_output_len, validate_output_slices, Indicator, IndicatorMetadata, IndicatorStream,
};
use crate::core::types::{IndicatorCategory, Real};
use crate::core::validation::{expect_option_count, parse_usize_option, single_input};
use crate::state::{validate_history_capacity, IndicatorState, RingHistory};

const METADATA: IndicatorMetadata = IndicatorMetadata {
    name: "ema",
    full_name: "Exponential Moving Average",
    category: IndicatorCategory::Overlay,
    input_names: &["real"],
    option_names: &["period"],
    output_names: &["ema"],
};

/// Typed EMA indicator entry point for batch, stream, and state APIs.
#[derive(Debug, Clone, Copy)]
pub struct Ema;

impl Indicator for Ema {
    fn metadata(&self) -> &'static IndicatorMetadata {
        &METADATA
    }

    fn lookback(&self, options: &[Real]) -> Result<usize, IndicatorError> {
        let _ = parse_period(options, METADATA.name)?;
        Ok(0)
    }

    fn run(&self, inputs: &[&[Real]], options: &[Real]) -> Result<Vec<Vec<Real>>, IndicatorError> {
        let input = single_input(METADATA.name, inputs)?;
        let period = parse_period(options, METADATA.name)?;
        let mut output = vec![0.0; input.len()];
        let produced = run_ema_batch(input, 2.0 / (period as Real + 1.0), &mut output);
        debug_assert_eq!(produced, input.len());
        Ok(vec![output])
    }

    fn run_in_place(
        &self,
        inputs: &[&[Real]],
        options: &[Real],
        outputs: &mut [&mut [Real]],
    ) -> Result<usize, IndicatorError> {
        let input = single_input(METADATA.name, inputs)?;
        let period = parse_period(options, METADATA.name)?;
        validate_output_slices(&METADATA, outputs, 1)?;
        ensure_output_len(&METADATA, outputs[0].len(), input.len(), 0)?;
        Ok(run_ema_batch(
            input,
            2.0 / (period as Real + 1.0),
            &mut outputs[0][..input.len()],
        ))
    }

    fn create_stream(
        &self,
        options: &[Real],
    ) -> Result<Option<Box<dyn IndicatorStream>>, IndicatorError> {
        Ok(Some(Box::new(EmaStream::new(options)?)))
    }
}

impl Ema {
    /// Build a typed EMA state wrapper with a bounded history buffer.
    pub fn state(options: &[Real], history_capacity: usize) -> Result<EmaState, IndicatorError> {
        EmaState::new(options, history_capacity)
    }
}

#[derive(Clone)]
struct EmaStream {
    multiplier: Real,
    last: Option<Real>,
    progress: usize,
}

impl EmaStream {
    fn new(options: &[Real]) -> Result<Self, IndicatorError> {
        let period = parse_period(options, METADATA.name)?;
        Ok(Self {
            multiplier: 2.0 / (period as Real + 1.0),
            last: None,
            progress: 0,
        })
    }

    fn update_one(&mut self, sample: Real) -> Real {
        let value = match self.last {
            Some(last) => (sample - last).mul_add(self.multiplier, last),
            None => sample,
        };
        self.last = Some(value);
        self.progress += 1;
        value
    }
}

impl IndicatorStream for EmaStream {
    fn metadata(&self) -> &'static IndicatorMetadata {
        &METADATA
    }

    fn progress(&self) -> usize {
        self.progress
    }

    fn feed(&mut self, inputs: &[&[Real]]) -> Result<Vec<Vec<Real>>, IndicatorError> {
        let input = single_input(METADATA.name, inputs)?;
        let mut output = vec![0.0; input.len()];
        let produced = self.feed_in_place(inputs, &mut [&mut output])?;
        debug_assert_eq!(produced, input.len());
        Ok(vec![output])
    }

    fn feed_in_place(
        &mut self,
        inputs: &[&[Real]],
        outputs: &mut [&mut [Real]],
    ) -> Result<usize, IndicatorError> {
        let input = single_input(METADATA.name, inputs)?;
        validate_output_slices(&METADATA, outputs, 1)?;
        ensure_output_len(&METADATA, outputs[0].len(), input.len(), 0)?;
        if input.is_empty() {
            return Ok(0);
        }
        for (out, &sample) in outputs[0][..input.len()].iter_mut().zip(input.iter()) {
            *out = self.update_one(sample);
        }

        Ok(input.len())
    }
}

/// Typed EMA state wrapper with bounded history for incremental callers.
pub struct EmaState {
    multiplier: Real,
    stream: EmaStream,
    history: RingHistory<Real>,
}

impl EmaState {
    /// Construct the typed EMA state wrapper from validated options.
    pub fn new(options: &[Real], history_capacity: usize) -> Result<Self, IndicatorError> {
        let period = parse_period(options, METADATA.name)?;
        validate_history_capacity(METADATA.name, history_capacity)?;
        Ok(Self {
            multiplier: 2.0 / (period as Real + 1.0),
            stream: EmaStream::new(options)?,
            history: RingHistory::new(history_capacity),
        })
    }
}

impl IndicatorState for EmaState {
    type Input = Real;
    type Output = Real;

    fn update(&mut self, input: Self::Input) -> Option<Self::Output> {
        let value = self.stream.update_one(input);
        self.history.push(value);
        Some(value)
    }

    fn latest(&self) -> Option<Self::Output> {
        self.history.latest().cloned()
    }

    fn get(&self, index_from_latest: usize) -> Option<Self::Output> {
        self.history.get(index_from_latest).cloned()
    }

    fn len(&self) -> usize {
        self.history.len()
    }

    fn history_capacity(&self) -> usize {
        self.history.capacity()
    }

    fn reset(&mut self) {
        self.stream = EmaStream {
            multiplier: self.multiplier,
            last: None,
            progress: 0,
        };
        self.history.clear();
    }
}

fn run_ema_batch(input: &[Real], multiplier: Real, output: &mut [Real]) -> usize {
    if input.is_empty() {
        return 0;
    }

    debug_assert!(output.len() >= input.len());

    let mut value = input[0];
    // SAFETY: `input_ptr` traverses the initialized `input[1..]` region exactly
    // once and `out_ptr` writes exactly `input.len()` elements into `output`.
    // The debug assertion above guarantees the destination capacity.
    unsafe {
        let mut input_ptr = input.as_ptr().add(1);
        let mut out_ptr = output.as_mut_ptr();
        *out_ptr = value;
        out_ptr = out_ptr.add(1);

        for _ in 1..input.len() {
            let sample = *input_ptr;
            value = (sample - value).mul_add(multiplier, value);
            *out_ptr = value;
            input_ptr = input_ptr.add(1);
            out_ptr = out_ptr.add(1);
        }
    }

    input.len()
}

fn parse_period(options: &[Real], indicator: &'static str) -> Result<usize, IndicatorError> {
    expect_option_count(indicator, options, 1)?;
    parse_usize_option(indicator, options, 0, "period", 1)
}
