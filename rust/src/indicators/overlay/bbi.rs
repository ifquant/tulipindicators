//! Bull and Bear Index (`bbi`) averages four simple moving averages (`n1`, `n2`, `n3`, `n4`).
//!
//! Conventionally configured as `(3, 6, 12, 24)` in China futures technical analysis.
//! The batch kernel maintains four rolling sums in a single pass with zero intermediate
//! allocations and lookback `max(n1, n2, n3, n4) - 1`.

use crate::core::error::IndicatorError;
use crate::core::indicator::{
    ensure_output_len, validate_output_slices, Indicator, IndicatorMetadata, IndicatorStream,
};
use crate::core::types::{IndicatorCategory, Real};
use crate::core::validation::{expect_option_count, parse_usize_option, single_input};
use crate::indicators::shared::RingSum;

const METADATA: IndicatorMetadata = IndicatorMetadata {
    name: "bbi",
    full_name: "Bull and Bear Index",
    category: IndicatorCategory::Overlay,
    input_names: &["real"],
    option_names: &["period1", "period2", "period3", "period4"],
    output_names: &["bbi"],
};

/// Typed Bull and Bear Index (`BBI`) entry point for batch and stream APIs.
#[derive(Debug, Clone, Copy)]
pub struct Bbi;

impl Indicator for Bbi {
    fn metadata(&self) -> &'static IndicatorMetadata {
        &METADATA
    }

    fn lookback(&self, options: &[Real]) -> Result<usize, IndicatorError> {
        let periods = parse_options(options)?;
        Ok(max_period(periods) - 1)
    }

    fn run(&self, inputs: &[&[Real]], options: &[Real]) -> Result<Vec<Vec<Real>>, IndicatorError> {
        let input = single_input(METADATA.name, inputs)?;
        let periods = parse_options(options)?;
        let output_len = input.len().saturating_sub(max_period(periods) - 1);
        let mut output = vec![0.0; output_len];
        let produced = run_bbi_batch(input, periods, &mut output);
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
        let periods = parse_options(options)?;
        validate_output_slices(&METADATA, outputs, 1)?;
        let output_len = input.len().saturating_sub(max_period(periods) - 1);
        ensure_output_len(&METADATA, outputs[0].len(), output_len, 0)?;
        Ok(run_bbi_batch(input, periods, &mut outputs[0][..output_len]))
    }

    fn create_stream(
        &self,
        options: &[Real],
    ) -> Result<Option<Box<dyn IndicatorStream>>, IndicatorError> {
        Ok(Some(Box::new(BbiStream::new(options)?)))
    }
}

fn run_bbi_batch(input: &[Real], periods: [usize; 4], output: &mut [Real]) -> usize {
    let max_p = max_period(periods);
    let lookback = max_p - 1;
    if input.len() <= lookback {
        return 0;
    }

    let scales = [
        0.25 / periods[0] as Real,
        0.25 / periods[1] as Real,
        0.25 / periods[2] as Real,
        0.25 / periods[3] as Real,
    ];
    let mut sums = [0.0; 4];

    for (k, &p) in periods.iter().enumerate() {
        let start = max_p - p;
        let mut acc = 0.0;
        for &val in &input[start..max_p] {
            acc += val;
        }
        sums[k] = acc;
    }

    output[0] =
        sums[0] * scales[0] + sums[1] * scales[1] + sums[2] * scales[2] + sums[3] * scales[3];
    let mut out_index = 1usize;

    for index in max_p..input.len() {
        let cur = input[index];
        for k in 0..4 {
            sums[k] += cur - input[index - periods[k]];
        }
        output[out_index] =
            sums[0] * scales[0] + sums[1] * scales[1] + sums[2] * scales[2] + sums[3] * scales[3];
        out_index += 1;
    }

    out_index
}

#[derive(Clone)]
struct BbiStream {
    max_p: usize,
    scales: [Real; 4],
    progress: usize,
    rings: [RingSum; 4],
}

impl BbiStream {
    fn new(options: &[Real]) -> Result<Self, IndicatorError> {
        let periods = parse_options(options)?;
        Ok(Self {
            max_p: max_period(periods),
            scales: [
                0.25 / periods[0] as Real,
                0.25 / periods[1] as Real,
                0.25 / periods[2] as Real,
                0.25 / periods[3] as Real,
            ],
            progress: 0,
            rings: [
                RingSum::new(periods[0]),
                RingSum::new(periods[1]),
                RingSum::new(periods[2]),
                RingSum::new(periods[3]),
            ],
        })
    }
}

impl IndicatorStream for BbiStream {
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
            for ring in &mut self.rings {
                ring.push(value);
            }
            self.progress += 1;
            if self.progress >= self.max_p {
                let val = self.rings[0].sum * self.scales[0]
                    + self.rings[1].sum * self.scales[1]
                    + self.rings[2].sum * self.scales[2]
                    + self.rings[3].sum * self.scales[3];
                out.push(val);
            }
        }
        Ok(vec![out])
    }
}

#[inline]
fn max_period(periods: [usize; 4]) -> usize {
    periods[0].max(periods[1]).max(periods[2]).max(periods[3])
}

fn parse_options(options: &[Real]) -> Result<[usize; 4], IndicatorError> {
    expect_option_count(METADATA.name, options, 4)?;
    let p1 = parse_usize_option(METADATA.name, options, 0, "period1", 1)?;
    let p2 = parse_usize_option(METADATA.name, options, 1, "period2", 1)?;
    let p3 = parse_usize_option(METADATA.name, options, 2, "period3", 1)?;
    let p4 = parse_usize_option(METADATA.name, options, 3, "period4", 1)?;
    Ok([p1, p2, p3, p4])
}
