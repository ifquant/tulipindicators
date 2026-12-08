//! Bias Ratio (`bias`) measures percentage deviation of price from its rolling SMA.
//!
//! Formula: `BIAS(n) = (close - SMA(close, n)) / SMA(close, n) * 100.0`, with
//! lookback `period - 1`. Guarded to `0.0` when the rolling mean is zero.

use crate::core::error::IndicatorError;
use crate::core::indicator::{
    ensure_output_len, validate_output_slices, Indicator, IndicatorMetadata, IndicatorStream,
};
use crate::core::types::{IndicatorCategory, Real};
use crate::core::validation::{expect_option_count, parse_usize_option, single_input};
use crate::indicators::shared::RingSum;

const METADATA: IndicatorMetadata = IndicatorMetadata {
    name: "bias",
    full_name: "Bias Ratio",
    category: IndicatorCategory::Indicator,
    input_names: &["real"],
    option_names: &["period"],
    output_names: &["bias"],
};

/// Typed Bias Ratio entry point for batch and stream APIs.
#[derive(Debug, Clone, Copy)]
pub struct Bias;

impl Indicator for Bias {
    fn metadata(&self) -> &'static IndicatorMetadata {
        &METADATA
    }

    fn lookback(&self, options: &[Real]) -> Result<usize, IndicatorError> {
        let period = parse_options(options)?;
        Ok(period - 1)
    }

    fn run(&self, inputs: &[&[Real]], options: &[Real]) -> Result<Vec<Vec<Real>>, IndicatorError> {
        let input = single_input(METADATA.name, inputs)?;
        let period = parse_options(options)?;
        let output_len = input.len().saturating_sub(period - 1);
        let mut output = vec![0.0; output_len];
        let produced = run_bias_batch(input, period, &mut output);
        debug_assert_eq!(produced, output_len);
        Ok(vec![output])
    }

    fn run_in_place(
        &self,
        inputs: &[&[Real]],
        options: &[Real],
        outputs: &mut [&mut [Real]],
    ) -> Result<usize, IndicatorError> {
        let input = single_input(METADATA.name, inputs)?;
        let period = parse_options(options)?;
        validate_output_slices(&METADATA, outputs, 1)?;
        let output_len = input.len().saturating_sub(period - 1);
        ensure_output_len(&METADATA, outputs[0].len(), output_len, 0)?;
        Ok(run_bias_batch(input, period, &mut outputs[0][..output_len]))
    }

    fn create_stream(
        &self,
        options: &[Real],
    ) -> Result<Option<Box<dyn IndicatorStream>>, IndicatorError> {
        Ok(Some(Box::new(BiasStream::new(options)?)))
    }
}

fn run_bias_batch(input: &[Real], period: usize, output: &mut [Real]) -> usize {
    let lookback = period - 1;
    if input.len() <= lookback {
        return 0;
    }

    let scale = 1.0 / period as Real;
    let mut sum = 0.0;
    for &v in input.iter().take(period) {
        sum += v;
    }

    let first_ma = sum * scale;
    output[0] = bias_pct(input[lookback], first_ma);
    let mut out_index = 1usize;

    for index in period..input.len() {
        sum += input[index] - input[index - period];
        let ma = sum * scale;
        output[out_index] = bias_pct(input[index], ma);
        out_index += 1;
    }

    out_index
}

#[inline]
fn bias_pct(price: Real, ma: Real) -> Real {
    if ma.abs() <= 1e-12 {
        0.0
    } else {
        ((price - ma) / ma) * 100.0
    }
}

#[derive(Clone)]
struct BiasStream {
    period: usize,
    scale: Real,
    progress: usize,
    ring: RingSum,
}

impl BiasStream {
    fn new(options: &[Real]) -> Result<Self, IndicatorError> {
        let period = parse_options(options)?;
        Ok(Self {
            period,
            scale: 1.0 / period as Real,
            progress: 0,
            ring: RingSum::new(period),
        })
    }
}

impl IndicatorStream for BiasStream {
    fn metadata(&self) -> &'static IndicatorMetadata {
        &METADATA
    }

    fn progress(&self) -> usize {
        self.progress
    }

    fn feed(&mut self, inputs: &[&[Real]]) -> Result<Vec<Vec<Real>>, IndicatorError> {
        let input = single_input(METADATA.name, inputs)?;
        let mut out = Vec::new();
        for &value in input {
            self.ring.push(value);
            self.progress += 1;
            if self.progress >= self.period {
                out.push(bias_pct(value, self.ring.sum * self.scale));
            }
        }
        Ok(vec![out])
    }
}

fn parse_options(options: &[Real]) -> Result<usize, IndicatorError> {
    expect_option_count(METADATA.name, options, 1)?;
    parse_usize_option(METADATA.name, options, 0, "period", 1)
}
