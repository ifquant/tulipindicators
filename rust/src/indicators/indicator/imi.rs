//! Intraday Momentum Index (`imi`) applies RSI-style smoothing to open/close intraday moves.
//!
//! The indicator consumes open and close inputs and emits a bounded momentum value after the period
//! window has accumulated enough gains and losses.
use crate::core::error::IndicatorError;
use crate::core::indicator::{
    ensure_output_len, validate_output_slices, Indicator, IndicatorMetadata, IndicatorStream,
};
use crate::core::types::{IndicatorCategory, Real};
use crate::core::validation::{double_input, expect_option_count, parse_usize_option};

const METADATA: IndicatorMetadata = IndicatorMetadata {
    name: "imi",
    full_name: "Intraday Momentum Index",
    category: IndicatorCategory::Indicator,
    input_names: &["open", "close"],
    option_names: &["period"],
    output_names: &["imi"],
};

#[derive(Debug, Clone, Copy)]
pub struct Imi;

impl Indicator for Imi {
    fn metadata(&self) -> &'static IndicatorMetadata {
        &METADATA
    }

    fn lookback(&self, options: &[Real]) -> Result<usize, IndicatorError> {
        Ok(parse_period(options)?.saturating_sub(1))
    }

    fn run(&self, inputs: &[&[Real]], options: &[Real]) -> Result<Vec<Vec<Real>>, IndicatorError> {
        let (open, close) = double_input(METADATA.name, inputs)?;
        let period = parse_period(options)?;
        let output_len = open.len().saturating_sub(period.saturating_sub(1));
        let mut output = vec![0.0; output_len];
        let produced = run_imi_batch(open, close, period, &mut output);
        debug_assert_eq!(produced, output_len);
        Ok(vec![output])
    }

    fn run_in_place(
        &self,
        inputs: &[&[Real]],
        options: &[Real],
        outputs: &mut [&mut [Real]],
    ) -> Result<usize, IndicatorError> {
        let (open, close) = double_input(METADATA.name, inputs)?;
        let period = parse_period(options)?;
        let output_len = open.len().saturating_sub(period.saturating_sub(1));
        validate_output_slices(&METADATA, outputs, 1)?;
        ensure_output_len(&METADATA, outputs[0].len(), output_len, 0)?;
        Ok(run_imi_batch(
            open,
            close,
            period,
            &mut outputs[0][..output_len],
        ))
    }

    fn create_stream(
        &self,
        options: &[Real],
    ) -> Result<Option<Box<dyn IndicatorStream>>, IndicatorError> {
        Ok(Some(Box::new(ImiStream::new(options)?)))
    }
}

#[derive(Clone)]
struct ImiStream {
    period: usize,
    deltas: Vec<Real>,
    cursor: usize,
    progress: usize,
    upsum: Real,
    downsum: Real,
}

impl ImiStream {
    fn new(options: &[Real]) -> Result<Self, IndicatorError> {
        let period = parse_period(options)?;
        Ok(Self {
            period,
            deltas: vec![0.0; period],
            cursor: 0,
            progress: 0,
            upsum: 0.0,
            downsum: 0.0,
        })
    }
}

impl IndicatorStream for ImiStream {
    fn metadata(&self) -> &'static IndicatorMetadata {
        &METADATA
    }

    fn progress(&self) -> usize {
        self.progress
    }

    fn feed(&mut self, inputs: &[&[Real]]) -> Result<Vec<Vec<Real>>, IndicatorError> {
        let (open, _) = double_input(METADATA.name, inputs)?;
        let mut output = vec![0.0; open.len()];
        let written = self.feed_in_place(inputs, &mut [output.as_mut_slice()])?;
        output.truncate(written);
        Ok(vec![output])
    }

    fn feed_in_place(
        &mut self,
        inputs: &[&[Real]],
        outputs: &mut [&mut [Real]],
    ) -> Result<usize, IndicatorError> {
        let (open, close) = double_input(METADATA.name, inputs)?;
        validate_output_slices(&METADATA, outputs, 1)?;
        let lookback = self.period - 1;
        let expected = self
            .progress
            .saturating_add(open.len())
            .saturating_sub(lookback)
            .saturating_sub(self.progress.saturating_sub(lookback));
        ensure_output_len(&METADATA, outputs[0].len(), expected, 0)?;

        let out = &mut outputs[0];
        let mut written = 0usize;
        for (&o, &c) in open.iter().zip(close.iter()) {
            let delta = c - o;
            if self.progress < self.period {
                self.deltas[self.progress] = delta;
                if delta > 0.0 {
                    self.upsum += delta;
                } else {
                    self.downsum -= delta;
                }
                self.progress += 1;
                if self.progress == self.period {
                    out[written] = 100.0 * (self.upsum / (self.upsum + self.downsum));
                    written += 1;
                }
            } else {
                let removed = self.deltas[self.cursor];
                self.deltas[self.cursor] = delta;
                self.cursor = (self.cursor + 1) % self.period;
                if delta > 0.0 {
                    self.upsum += delta;
                } else {
                    self.downsum -= delta;
                }
                if removed > 0.0 {
                    self.upsum -= removed;
                } else {
                    self.downsum += removed;
                }
                self.progress += 1;
                out[written] = 100.0 * (self.upsum / (self.upsum + self.downsum));
                written += 1;
            }
        }
        Ok(written)
    }
}

fn parse_period(options: &[Real]) -> Result<usize, IndicatorError> {
    expect_option_count(METADATA.name, options, 1)?;
    parse_usize_option(METADATA.name, options, 0, "period", 2)
}

fn run_imi_batch(open: &[Real], close: &[Real], period: usize, output: &mut [Real]) -> usize {
    if open.len() < period {
        return 0;
    }

    let mut upsum = 0.0;
    let mut downsum = 0.0;

    for index in 0..period {
        let delta = close[index] - open[index];
        if delta > 0.0 {
            upsum += delta;
        } else {
            downsum -= delta;
        }
    }

    output[0] = 100.0 * (upsum / (upsum + downsum));
    let mut out_index = 1usize;

    for index in period..open.len() {
        let added = close[index] - open[index];
        let removed = close[index - period] - open[index - period];

        if added > 0.0 {
            upsum += added;
        } else {
            downsum -= added;
        }

        if removed > 0.0 {
            upsum -= removed;
        } else {
            downsum += removed;
        }

        output[out_index] = 100.0 * (upsum / (upsum + downsum));
        out_index += 1;
    }

    out_index
}
