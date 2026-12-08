//! Pairwise math indicators in this file share the same rolling-window shape:
//! `beta` computes a regression between two return series, while `correl`
//! computes Pearson correlation over the raw inputs. Both variants differ only
//! in which per-sample transform feeds the shared window sums.

use super::parse_positive_period;
use crate::core::error::IndicatorError;
use crate::core::indicator::{
    ensure_output_len, validate_output_slices, Indicator, IndicatorMetadata, IndicatorStream,
};
use crate::core::types::{IndicatorCategory, Real};
use crate::core::validation::double_input;

const BETA_METADATA: IndicatorMetadata = IndicatorMetadata {
    name: "beta",
    full_name: "Beta",
    category: IndicatorCategory::Math,
    input_names: &["real", "real"],
    option_names: &["period"],
    output_names: &["beta"],
};

const CORREL_METADATA: IndicatorMetadata = IndicatorMetadata {
    name: "correl",
    full_name: "Pearson Correlation Coefficient",
    category: IndicatorCategory::Math,
    input_names: &["real", "real"],
    option_names: &["period"],
    output_names: &["correl"],
};

#[derive(Debug, Clone, Copy)]
pub struct Beta;

#[derive(Debug, Clone, Copy)]
pub struct Correl;

// `beta` uses return-rate windows; `correl` uses raw samples.
impl Indicator for Beta {
    fn metadata(&self) -> &'static IndicatorMetadata {
        &BETA_METADATA
    }

    fn lookback(&self, options: &[Real]) -> Result<usize, IndicatorError> {
        parse_positive_period(BETA_METADATA.name, options)
    }

    fn run(&self, inputs: &[&[Real]], options: &[Real]) -> Result<Vec<Vec<Real>>, IndicatorError> {
        let (left, right) = double_input(BETA_METADATA.name, inputs)?;
        let period = parse_positive_period(BETA_METADATA.name, options)?;
        let output_len = left.len().saturating_sub(period);
        if output_len == 0 {
            return Ok(vec![Vec::new()]);
        }

        let mut output = vec![0.0; output_len];
        let produced = run_beta_batch(left, right, period, &mut output);
        debug_assert_eq!(produced, output_len);
        Ok(vec![output])
    }

    fn run_in_place(
        &self,
        inputs: &[&[Real]],
        options: &[Real],
        outputs: &mut [&mut [Real]],
    ) -> Result<usize, IndicatorError> {
        let (left, right) = double_input(BETA_METADATA.name, inputs)?;
        let period = parse_positive_period(BETA_METADATA.name, options)?;
        let output_len = left.len().saturating_sub(period);
        validate_output_slices(&BETA_METADATA, outputs, 1)?;
        ensure_output_len(&BETA_METADATA, outputs[0].len(), output_len, 0)?;
        Ok(run_beta_batch(
            left,
            right,
            period,
            &mut outputs[0][..output_len],
        ))
    }

    fn create_stream(
        &self,
        options: &[Real],
    ) -> Result<Option<Box<dyn IndicatorStream>>, IndicatorError> {
        Ok(Some(Box::new(BetaStream::new(options)?)))
    }
}

impl Indicator for Correl {
    fn metadata(&self) -> &'static IndicatorMetadata {
        &CORREL_METADATA
    }

    fn lookback(&self, options: &[Real]) -> Result<usize, IndicatorError> {
        Ok(parse_positive_period(CORREL_METADATA.name, options)? - 1)
    }

    fn run(&self, inputs: &[&[Real]], options: &[Real]) -> Result<Vec<Vec<Real>>, IndicatorError> {
        let (left, right) = double_input(CORREL_METADATA.name, inputs)?;
        let period = parse_positive_period(CORREL_METADATA.name, options)?;
        let output_len = left.len().saturating_sub(period - 1);
        if output_len == 0 {
            return Ok(vec![Vec::new()]);
        }

        let mut output = vec![0.0; output_len];
        let produced = run_correl_batch(left, right, period, &mut output);
        debug_assert_eq!(produced, output_len);
        Ok(vec![output])
    }

    fn run_in_place(
        &self,
        inputs: &[&[Real]],
        options: &[Real],
        outputs: &mut [&mut [Real]],
    ) -> Result<usize, IndicatorError> {
        let (left, right) = double_input(CORREL_METADATA.name, inputs)?;
        let period = parse_positive_period(CORREL_METADATA.name, options)?;
        let output_len = left.len().saturating_sub(period - 1);
        validate_output_slices(&CORREL_METADATA, outputs, 1)?;
        ensure_output_len(&CORREL_METADATA, outputs[0].len(), output_len, 0)?;
        Ok(run_correl_batch(
            left,
            right,
            period,
            &mut outputs[0][..output_len],
        ))
    }

    fn create_stream(
        &self,
        options: &[Real],
    ) -> Result<Option<Box<dyn IndicatorStream>>, IndicatorError> {
        Ok(Some(Box::new(CorrelStream::new(options)?)))
    }
}

#[derive(Clone)]
struct BetaStream {
    period: usize,
    prev_left: Option<Real>,
    prev_right: Option<Real>,
    x_ring: Vec<Real>,
    y_ring: Vec<Real>,
    cursor: usize,
    filled: usize,
    progress: usize,
    sx: Real,
    sy: Real,
    sxx: Real,
    sxy: Real,
}

impl BetaStream {
    fn new(options: &[Real]) -> Result<Self, IndicatorError> {
        let period = parse_positive_period(BETA_METADATA.name, options)?;
        Ok(Self {
            period,
            prev_left: None,
            prev_right: None,
            x_ring: vec![0.0; period],
            y_ring: vec![0.0; period],
            cursor: 0,
            filled: 0,
            progress: 0,
            sx: 0.0,
            sy: 0.0,
            sxx: 0.0,
            sxy: 0.0,
        })
    }
}

impl IndicatorStream for BetaStream {
    fn metadata(&self) -> &'static IndicatorMetadata {
        &BETA_METADATA
    }

    fn progress(&self) -> usize {
        self.progress
    }

    fn feed(&mut self, inputs: &[&[Real]]) -> Result<Vec<Vec<Real>>, IndicatorError> {
        let (left, _) = double_input(BETA_METADATA.name, inputs)?;
        let mut output = vec![0.0; left.len()];
        let written = self.feed_in_place(inputs, &mut [output.as_mut_slice()])?;
        output.truncate(written);
        Ok(vec![output])
    }

    fn feed_in_place(
        &mut self,
        inputs: &[&[Real]],
        outputs: &mut [&mut [Real]],
    ) -> Result<usize, IndicatorError> {
        let (left, right) = double_input(BETA_METADATA.name, inputs)?;
        validate_output_slices(&BETA_METADATA, outputs, 1)?;
        let lookback = self.period;
        let expected = self
            .progress
            .saturating_add(left.len())
            .saturating_sub(lookback)
            .saturating_sub(self.progress.saturating_sub(lookback));
        ensure_output_len(&BETA_METADATA, outputs[0].len(), expected, 0)?;

        let n = self.period as Real;
        let out = &mut outputs[0];
        let mut written = 0usize;
        for (&l, &r) in left.iter().zip(right.iter()) {
            let (Some(pl), Some(pr)) = (self.prev_left, self.prev_right) else {
                self.prev_left = Some(l);
                self.prev_right = Some(r);
                self.progress += 1;
                continue;
            };
            self.prev_left = Some(l);
            self.prev_right = Some(r);

            let add_x = return_rate(l, pl);
            let add_y = return_rate(r, pr);
            if self.filled < self.period {
                self.x_ring[self.filled] = add_x;
                self.y_ring[self.filled] = add_y;
                self.sx += add_x;
                self.sy += add_y;
                self.sxx += add_x * add_x;
                self.sxy += add_x * add_y;
                self.filled += 1;
                self.progress += 1;
                if self.filled == self.period {
                    let denom = (-self.sx).mul_add(self.sx, n * self.sxx);
                    out[written] = if denom != 0.0 {
                        ((-self.sx).mul_add(self.sy, n * self.sxy)) / denom
                    } else {
                        0.0
                    };
                    written += 1;
                }
            } else {
                let sub_x = self.x_ring[self.cursor];
                let sub_y = self.y_ring[self.cursor];
                self.x_ring[self.cursor] = add_x;
                self.y_ring[self.cursor] = add_y;
                self.cursor = (self.cursor + 1) % self.period;
                self.sx += add_x - sub_x;
                self.sy += add_y - sub_y;
                self.sxx += (-sub_x).mul_add(sub_x, add_x * add_x);
                self.sxy += (-sub_x).mul_add(sub_y, add_x * add_y);
                self.progress += 1;
                let denom = (-self.sx).mul_add(self.sx, n * self.sxx);
                out[written] = if denom != 0.0 {
                    ((-self.sx).mul_add(self.sy, n * self.sxy)) / denom
                } else {
                    0.0
                };
                written += 1;
            }
        }
        Ok(written)
    }
}

#[derive(Clone)]
struct CorrelStream {
    period: usize,
    x_ring: Vec<Real>,
    y_ring: Vec<Real>,
    cursor: usize,
    progress: usize,
    sx: Real,
    sy: Real,
    sxx: Real,
    syy: Real,
    sxy: Real,
}

impl CorrelStream {
    fn new(options: &[Real]) -> Result<Self, IndicatorError> {
        let period = parse_positive_period(CORREL_METADATA.name, options)?;
        Ok(Self {
            period,
            x_ring: vec![0.0; period],
            y_ring: vec![0.0; period],
            cursor: 0,
            progress: 0,
            sx: 0.0,
            sy: 0.0,
            sxx: 0.0,
            syy: 0.0,
            sxy: 0.0,
        })
    }
}

impl IndicatorStream for CorrelStream {
    fn metadata(&self) -> &'static IndicatorMetadata {
        &CORREL_METADATA
    }

    fn progress(&self) -> usize {
        self.progress
    }

    fn feed(&mut self, inputs: &[&[Real]]) -> Result<Vec<Vec<Real>>, IndicatorError> {
        let (left, _) = double_input(CORREL_METADATA.name, inputs)?;
        let mut output = vec![0.0; left.len()];
        let written = self.feed_in_place(inputs, &mut [output.as_mut_slice()])?;
        output.truncate(written);
        Ok(vec![output])
    }

    fn feed_in_place(
        &mut self,
        inputs: &[&[Real]],
        outputs: &mut [&mut [Real]],
    ) -> Result<usize, IndicatorError> {
        let (left, right) = double_input(CORREL_METADATA.name, inputs)?;
        validate_output_slices(&CORREL_METADATA, outputs, 1)?;
        let lookback = self.period - 1;
        let expected = self
            .progress
            .saturating_add(left.len())
            .saturating_sub(lookback)
            .saturating_sub(self.progress.saturating_sub(lookback));
        ensure_output_len(&CORREL_METADATA, outputs[0].len(), expected, 0)?;

        let n = self.period as Real;
        let out = &mut outputs[0];
        let mut written = 0usize;
        for (&add_x, &add_y) in left.iter().zip(right.iter()) {
            if self.progress < self.period {
                self.x_ring[self.progress] = add_x;
                self.y_ring[self.progress] = add_y;
                self.sx += add_x;
                self.sy += add_y;
                self.sxx += add_x * add_x;
                self.syy += add_y * add_y;
                self.sxy += add_x * add_y;
                self.progress += 1;
                if self.progress == self.period {
                    let xdiff = (-self.sx).mul_add(self.sx, n * self.sxx);
                    let ydiff = (-self.sy).mul_add(self.sy, n * self.syy);
                    let denom = xdiff * ydiff;
                    out[written] = if denom > 0.0 {
                        ((-self.sx).mul_add(self.sy, n * self.sxy)) / denom.sqrt()
                    } else {
                        0.0
                    };
                    written += 1;
                }
            } else {
                let sub_x = self.x_ring[self.cursor];
                let sub_y = self.y_ring[self.cursor];
                self.x_ring[self.cursor] = add_x;
                self.y_ring[self.cursor] = add_y;
                self.cursor = (self.cursor + 1) % self.period;
                self.sx += add_x - sub_x;
                self.sy += add_y - sub_y;
                self.sxx += (-sub_x).mul_add(sub_x, add_x * add_x);
                self.syy += (-sub_y).mul_add(sub_y, add_y * add_y);
                self.sxy += (-sub_x).mul_add(sub_y, add_x * add_y);
                self.progress += 1;
                let xdiff = (-self.sx).mul_add(self.sx, n * self.sxx);
                let ydiff = (-self.sy).mul_add(self.sy, n * self.syy);
                let denom = xdiff * ydiff;
                out[written] = if denom > 0.0 {
                    ((-self.sx).mul_add(self.sy, n * self.sxy)) / denom.sqrt()
                } else {
                    0.0
                };
                written += 1;
            }
        }
        Ok(written)
    }
}

// The two batch helpers below differ only in the per-sample transform that
// feeds the shared window statistics.
fn return_rate(current: Real, previous: Real) -> Real {
    if previous != 0.0 {
        (current - previous) / previous
    } else {
        0.0
    }
}

fn run_beta_batch(left: &[Real], right: &[Real], period: usize, output: &mut [Real]) -> usize {
    if left.len() <= period {
        return 0;
    }

    let n = period as Real;
    let mut sx = 0.0;
    let mut sy = 0.0;
    let mut sxx = 0.0;
    let mut sxy = 0.0;

    for index in 1..=period {
        let x = return_rate(left[index], left[index - 1]);
        let y = return_rate(right[index], right[index - 1]);
        sx += x;
        sy += y;
        sxx += x * x;
        sxy += x * y;
    }

    let mut out_index = 0usize;
    let mut denom = (-sx).mul_add(sx, n * sxx);
    output[out_index] = if denom != 0.0 {
        ((-sx).mul_add(sy, n * sxy)) / denom
    } else {
        0.0
    };
    out_index += 1;

    for end in (period + 1)..left.len() {
        let add_x = return_rate(left[end], left[end - 1]);
        let add_y = return_rate(right[end], right[end - 1]);
        let trailing = end - period;
        let sub_x = return_rate(left[trailing], left[trailing - 1]);
        let sub_y = return_rate(right[trailing], right[trailing - 1]);

        sx += add_x - sub_x;
        sy += add_y - sub_y;
        sxx += (-sub_x).mul_add(sub_x, add_x * add_x);
        sxy += (-sub_x).mul_add(sub_y, add_x * add_y);

        denom = (-sx).mul_add(sx, n * sxx);
        output[out_index] = if denom != 0.0 {
            ((-sx).mul_add(sy, n * sxy)) / denom
        } else {
            0.0
        };
        out_index += 1;
    }

    out_index
}

fn run_correl_batch(left: &[Real], right: &[Real], period: usize, output: &mut [Real]) -> usize {
    if left.len() < period {
        return 0;
    }

    let n = period as Real;
    let mut sx = 0.0;
    let mut sy = 0.0;
    let mut sxx = 0.0;
    let mut syy = 0.0;
    let mut sxy = 0.0;

    for index in 0..period {
        let x = left[index];
        let y = right[index];
        sx += x;
        sy += y;
        sxx += x * x;
        syy += y * y;
        sxy += x * y;
    }

    let mut out_index = 0usize;
    let mut xdiff = (-sx).mul_add(sx, n * sxx);
    let mut ydiff = (-sy).mul_add(sy, n * syy);
    let mut denom = xdiff * ydiff;
    output[out_index] = if denom > 0.0 {
        ((-sx).mul_add(sy, n * sxy)) / denom.sqrt()
    } else {
        0.0
    };
    out_index += 1;

    for end in period..left.len() {
        let add_x = left[end];
        let add_y = right[end];
        let sub_x = left[end - period];
        let sub_y = right[end - period];

        sx += add_x - sub_x;
        sy += add_y - sub_y;
        sxx += (-sub_x).mul_add(sub_x, add_x * add_x);
        syy += (-sub_y).mul_add(sub_y, add_y * add_y);
        sxy += (-sub_x).mul_add(sub_y, add_x * add_y);

        xdiff = (-sx).mul_add(sx, n * sxx);
        ydiff = (-sy).mul_add(sy, n * syy);
        denom = xdiff * ydiff;
        output[out_index] = if denom > 0.0 {
            ((-sx).mul_add(sy, n * sxy)) / denom.sqrt()
        } else {
            0.0
        };
        out_index += 1;
    }

    out_index
}
