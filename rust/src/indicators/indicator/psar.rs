//! Parabolic SAR (`psar`) tracks a trend-following stop using acceleration and extreme-point state.
//!
//! The state machine mirrors the C implementation closely so reversals, acceleration updates, and
//! clamping rules stay explicit in the hot loop.
use crate::core::error::IndicatorError;
use crate::core::indicator::{
    ensure_output_len, validate_output_slices, Indicator, IndicatorMetadata, IndicatorStream,
};
use crate::core::types::{IndicatorCategory, Real};
use crate::core::validation::{double_input, expect_option_count};

const METADATA: IndicatorMetadata = IndicatorMetadata {
    name: "psar",
    full_name: "Parabolic SAR",
    category: IndicatorCategory::Indicator,
    input_names: &["high", "low"],
    option_names: &["acceleration_factor_step", "acceleration_factor_maximum"],
    output_names: &["psar"],
};

#[derive(Debug, Clone, Copy)]
pub struct Psar;

impl Indicator for Psar {
    fn metadata(&self) -> &'static IndicatorMetadata {
        &METADATA
    }

    fn lookback(&self, options: &[Real]) -> Result<usize, IndicatorError> {
        let _ = parse_options(options)?;
        Ok(1)
    }

    fn run(&self, inputs: &[&[Real]], options: &[Real]) -> Result<Vec<Vec<Real>>, IndicatorError> {
        let (high, _low) = double_input(METADATA.name, inputs)?;
        let output_len = high.len().saturating_sub(1);
        let mut output = vec![0.0; output_len];
        let mut stream = PsarStream::new(options)?;
        let produced = stream.feed_in_place(inputs, &mut [output.as_mut_slice()])?;
        output.truncate(produced);
        Ok(vec![output])
    }

    fn run_in_place(
        &self,
        inputs: &[&[Real]],
        options: &[Real],
        outputs: &mut [&mut [Real]],
    ) -> Result<usize, IndicatorError> {
        let mut stream = PsarStream::new(options)?;
        stream.feed_in_place(inputs, outputs)
    }

    fn create_stream(
        &self,
        options: &[Real],
    ) -> Result<Option<Box<dyn IndicatorStream>>, IndicatorError> {
        Ok(Some(Box::new(PsarStream::new(options)?)))
    }
}

#[derive(Clone)]
struct PsarStream {
    accel_step: Real,
    accel_max: Real,
    progress: usize,
    first: Option<(Real, Real)>,
    state: Option<PsarState>,
}

#[derive(Clone, Copy)]
struct PsarState {
    long: bool,
    sar: Real,
    extreme: Real,
    accel: Real,
    prev_high: Real,
    prev_low: Real,
    prev2_high: Real,
    prev2_low: Real,
    has_prev2: bool,
}

impl PsarStream {
    fn new(options: &[Real]) -> Result<Self, IndicatorError> {
        let (accel_step, accel_max) = parse_options(options)?;
        Ok(Self {
            accel_step,
            accel_max,
            progress: 0,
            first: None,
            state: None,
        })
    }
}

impl IndicatorStream for PsarStream {
    fn metadata(&self) -> &'static IndicatorMetadata {
        &METADATA
    }

    fn progress(&self) -> usize {
        self.progress
    }

    fn feed(&mut self, inputs: &[&[Real]]) -> Result<Vec<Vec<Real>>, IndicatorError> {
        let (high, _low) = double_input(METADATA.name, inputs)?;
        let expected = if self.progress == 0 {
            high.len().saturating_sub(1)
        } else {
            high.len()
        };
        let mut output = vec![0.0; expected];
        let produced = self.feed_in_place(inputs, &mut [output.as_mut_slice()])?;
        output.truncate(produced);
        Ok(vec![output])
    }

    fn feed_in_place(
        &mut self,
        inputs: &[&[Real]],
        outputs: &mut [&mut [Real]],
    ) -> Result<usize, IndicatorError> {
        let (high, low) = double_input(METADATA.name, inputs)?;
        validate_output_slices(&METADATA, outputs, 1)?;
        let expected = if self.progress == 0 {
            high.len().saturating_sub(1)
        } else {
            high.len()
        };
        ensure_output_len(&METADATA, outputs[0].len(), expected, 0)?;

        let out = &mut outputs[0];
        let mut written = 0usize;
        for (&high, &low) in high.iter().zip(low.iter()) {
            match (self.first, self.state) {
                (None, None) => {
                    self.first = Some((high, low));
                }
                (Some((first_high, first_low)), None) => {
                    let long = first_high + first_low <= high + low;
                    let sar = if long { first_low } else { first_high };
                    let extreme = if long { first_high } else { first_low };
                    let mut state = PsarState {
                        long,
                        sar,
                        extreme,
                        accel: self.accel_step,
                        prev_high: first_high,
                        prev_low: first_low,
                        prev2_high: 0.0,
                        prev2_low: 0.0,
                        has_prev2: false,
                    };
                    out[written] = state.advance(high, low, self.accel_step, self.accel_max);
                    written += 1;
                    self.state = Some(state);
                    self.first = Some((high, low));
                }
                (_, Some(mut state)) => {
                    out[written] = state.advance(high, low, self.accel_step, self.accel_max);
                    written += 1;
                    self.state = Some(state);
                    self.first = Some((high, low));
                }
            }

            self.progress += 1;
        }

        Ok(written)
    }
}

impl PsarState {
    fn advance(&mut self, high: Real, low: Real, accel_step: Real, accel_max: Real) -> Real {
        self.sar = (self.extreme - self.sar).mul_add(self.accel, self.sar);

        if self.long {
            self.advance_long(high, accel_step, accel_max);
        } else {
            self.advance_short(low, accel_step, accel_max);
        }

        if (self.long && low < self.sar) || (!self.long && high > self.sar) {
            self.accel = accel_step;
            self.sar = self.extreme;
            self.long = !self.long;
            self.extreme = if self.long { high } else { low };
        }

        let output = self.sar;
        self.prev2_high = self.prev_high;
        self.prev2_low = self.prev_low;
        self.has_prev2 = true;
        self.prev_high = high;
        self.prev_low = low;
        output
    }

    fn advance_long(&mut self, high: Real, accel_step: Real, accel_max: Real) {
        if self.has_prev2 {
            self.sar = self.sar.min(self.prev2_low);
        }
        self.sar = self.sar.min(self.prev_low);

        if high > self.extreme {
            if self.accel < accel_max {
                self.accel = (self.accel + accel_step).min(accel_max);
            }
            self.extreme = high;
        }
    }

    fn advance_short(&mut self, low: Real, accel_step: Real, accel_max: Real) {
        if self.has_prev2 {
            self.sar = self.sar.max(self.prev2_high);
        }
        self.sar = self.sar.max(self.prev_high);

        if low < self.extreme {
            if self.accel < accel_max {
                self.accel = (self.accel + accel_step).min(accel_max);
            }
            self.extreme = low;
        }
    }
}

fn parse_options(options: &[Real]) -> Result<(Real, Real), IndicatorError> {
    expect_option_count(METADATA.name, options, 2)?;
    let accel_step = options[0];
    let accel_max = options[1];

    if !accel_step.is_finite() || accel_step <= 0.0 {
        return Err(IndicatorError::InvalidOption {
            indicator: METADATA.name,
            option: "acceleration_factor_step",
            value: accel_step,
            reason: "expected a finite value > 0",
        });
    }

    if !accel_max.is_finite() || accel_max <= accel_step {
        return Err(IndicatorError::InvalidOption {
            indicator: METADATA.name,
            option: "acceleration_factor_maximum",
            value: accel_max,
            reason: "expected a finite value > acceleration_factor_step",
        });
    }

    Ok((accel_step, accel_max))
}
