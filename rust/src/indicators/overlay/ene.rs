//! Envelope Channel (`ene`) builds asymmetric percentage bands around a rolling SMA.
//!
//! Conventionally configured as `(10, 11, 9)` in China futures charting:
//! - `ene_upper = (1 + upper_pct / 100) * SMA(real, period)`
//! - `ene_lower = (1 - lower_pct / 100) * SMA(real, period)`
//! - `ene_middle = 0.5 * (ene_upper + ene_lower)`
//!
//! Outputs follow the standard channel ordering (`ene_lower`, `ene_middle`,
//! `ene_upper`) with lookback `period - 1`.

use crate::core::error::IndicatorError;
use crate::core::indicator::{
    ensure_output_len, validate_output_slices, Indicator, IndicatorMetadata, IndicatorStream,
};
use crate::core::types::{IndicatorCategory, Real};
use crate::core::validation::{expect_option_count, parse_usize_option, single_input};
use crate::indicators::shared::RingSum;

const METADATA: IndicatorMetadata = IndicatorMetadata {
    name: "ene",
    full_name: "Envelope Channel (ENE)",
    category: IndicatorCategory::Overlay,
    input_names: &["real"],
    option_names: &["period", "upper_pct", "lower_pct"],
    output_names: &["ene_lower", "ene_middle", "ene_upper"],
};

/// Typed Envelope Channel (`ENE`) entry point for batch and stream APIs.
#[derive(Debug, Clone, Copy)]
pub struct Ene;

impl Indicator for Ene {
    fn metadata(&self) -> &'static IndicatorMetadata {
        &METADATA
    }

    fn lookback(&self, options: &[Real]) -> Result<usize, IndicatorError> {
        let (period, _, _) = parse_options(options)?;
        Ok(period - 1)
    }

    fn run(&self, inputs: &[&[Real]], options: &[Real]) -> Result<Vec<Vec<Real>>, IndicatorError> {
        let input = single_input(METADATA.name, inputs)?;
        let (period, upper_pct, lower_pct) = parse_options(options)?;
        let output_len = input.len().saturating_sub(period - 1);
        let mut lower = vec![0.0; output_len];
        let mut middle = vec![0.0; output_len];
        let mut upper = vec![0.0; output_len];

        let produced = run_ene_batch(
            input,
            period,
            upper_pct,
            lower_pct,
            (&mut lower, &mut middle, &mut upper),
        );
        debug_assert_eq!(produced, output_len);
        Ok(vec![lower, middle, upper])
    }

    fn run_in_place(
        &self,
        inputs: &[&[Real]],
        options: &[Real],
        outputs: &mut [&mut [Real]],
    ) -> Result<usize, IndicatorError> {
        let input = single_input(METADATA.name, inputs)?;
        let (period, upper_pct, lower_pct) = parse_options(options)?;
        validate_output_slices(&METADATA, outputs, 3)?;
        let output_len = input.len().saturating_sub(period - 1);
        ensure_output_len(&METADATA, outputs[0].len(), output_len, 0)?;
        ensure_output_len(&METADATA, outputs[1].len(), output_len, 1)?;
        ensure_output_len(&METADATA, outputs[2].len(), output_len, 2)?;
        let (first, rest) = outputs.split_at_mut(1);
        let (second, third) = rest.split_at_mut(1);
        Ok(run_ene_batch(
            input,
            period,
            upper_pct,
            lower_pct,
            (
                &mut first[0][..output_len],
                &mut second[0][..output_len],
                &mut third[0][..output_len],
            ),
        ))
    }

    fn create_stream(
        &self,
        options: &[Real],
    ) -> Result<Option<Box<dyn IndicatorStream>>, IndicatorError> {
        Ok(Some(Box::new(EneStream::new(options)?)))
    }
}

fn run_ene_batch(
    input: &[Real],
    period: usize,
    upper_pct: Real,
    lower_pct: Real,
    outputs: (&mut [Real], &mut [Real], &mut [Real]),
) -> usize {
    let (lower, middle, upper) = outputs;
    let lookback = period - 1;
    if input.len() <= lookback {
        return 0;
    }

    let scale = 1.0 / period as Real;
    let upper_mult = 1.0 + upper_pct / 100.0;
    let lower_mult = 1.0 - lower_pct / 100.0;
    let mid_mult = 0.5 * (upper_mult + lower_mult);

    let mut sum = 0.0;
    for &v in input.iter().take(period) {
        sum += v;
    }

    let first_ma = sum * scale;
    lower[0] = first_ma * lower_mult;
    middle[0] = first_ma * mid_mult;
    upper[0] = first_ma * upper_mult;
    let mut out_index = 1usize;

    for index in period..input.len() {
        sum += input[index] - input[index - period];
        let ma = sum * scale;
        lower[out_index] = ma * lower_mult;
        middle[out_index] = ma * mid_mult;
        upper[out_index] = ma * upper_mult;
        out_index += 1;
    }

    out_index
}

#[derive(Clone)]
struct EneStream {
    period: usize,
    scale: Real,
    lower_mult: Real,
    mid_mult: Real,
    upper_mult: Real,
    progress: usize,
    ring: RingSum,
}

impl EneStream {
    fn new(options: &[Real]) -> Result<Self, IndicatorError> {
        let (period, upper_pct, lower_pct) = parse_options(options)?;
        let upper_mult = 1.0 + upper_pct / 100.0;
        let lower_mult = 1.0 - lower_pct / 100.0;
        Ok(Self {
            period,
            scale: 1.0 / period as Real,
            lower_mult,
            mid_mult: 0.5 * (upper_mult + lower_mult),
            upper_mult,
            progress: 0,
            ring: RingSum::new(period),
        })
    }
}

impl IndicatorStream for EneStream {
    fn metadata(&self) -> &'static IndicatorMetadata {
        &METADATA
    }

    fn progress(&self) -> usize {
        self.progress
    }

    fn feed(&mut self, inputs: &[&[Real]]) -> Result<Vec<Vec<Real>>, IndicatorError> {
        let input = single_input(METADATA.name, inputs)?;
        let mut lower = Vec::new();
        let mut middle = Vec::new();
        let mut upper = Vec::new();
        for &value in input {
            self.ring.push(value);
            self.progress += 1;
            if self.progress >= self.period {
                let ma = self.ring.sum * self.scale;
                lower.push(ma * self.lower_mult);
                middle.push(ma * self.mid_mult);
                upper.push(ma * self.upper_mult);
            }
        }
        Ok(vec![lower, middle, upper])
    }
}

fn parse_options(options: &[Real]) -> Result<(usize, Real, Real), IndicatorError> {
    expect_option_count(METADATA.name, options, 3)?;
    let period = parse_usize_option(METADATA.name, options, 0, "period", 1)?;
    let upper_pct = options[1];
    if !upper_pct.is_finite() || upper_pct < 0.0 {
        return Err(IndicatorError::InvalidOption {
            indicator: METADATA.name,
            option: "upper_pct",
            value: upper_pct,
            reason: "expected a finite non-negative percentage",
        });
    }
    let lower_pct = options[2];
    if !lower_pct.is_finite() || !(0.0..100.0).contains(&lower_pct) {
        return Err(IndicatorError::InvalidOption {
            indicator: METADATA.name,
            option: "lower_pct",
            value: lower_pct,
            reason: "expected a finite percentage in [0, 100)",
        });
    }
    Ok((period, upper_pct, lower_pct))
}
