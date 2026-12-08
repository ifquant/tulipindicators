//! China futures KDJ Stochastic Oscillator (`kdj`).
//!
//! Inputs are `high`, `low`, and `close` series plus `period`, `k_smooth`, and
//! `d_smooth` options (conventionally `9, 3, 3`). Unlike simple-averaged
//! Western `stoch`, `kdj` smooths raw RSV with Chinese-standard exponential
//! `SMA(x, m, 1)` weights seeded at `50.0` and emits `kdj_k`, `kdj_d`, and
//! `kdj_j = 3*K - 2*D` with lookback `period - 1`.

use crate::core::error::IndicatorError;
use crate::core::indicator::{
    ensure_output_len, validate_output_slices, Indicator, IndicatorMetadata, IndicatorStream,
};
use crate::core::types::{IndicatorCategory, Real};
use crate::core::validation::{expect_option_count, parse_usize_option, triple_input};
use crate::indicators::shared::{ExtremaKind, MonotonicQueue};

const METADATA: IndicatorMetadata = IndicatorMetadata {
    name: "kdj",
    full_name: "China Futures KDJ Oscillator",
    category: IndicatorCategory::Indicator,
    input_names: &["high", "low", "close"],
    option_names: &["period", "k_smooth", "d_smooth"],
    output_names: &["kdj_k", "kdj_d", "kdj_j"],
};

/// Typed China futures KDJ oscillator entry point for batch and stream APIs.
#[derive(Debug, Clone, Copy)]
pub struct Kdj;

impl Indicator for Kdj {
    fn metadata(&self) -> &'static IndicatorMetadata {
        &METADATA
    }

    fn lookback(&self, options: &[Real]) -> Result<usize, IndicatorError> {
        let (period, _, _) = parse_options(options)?;
        Ok(period - 1)
    }

    fn run(&self, inputs: &[&[Real]], options: &[Real]) -> Result<Vec<Vec<Real>>, IndicatorError> {
        let (high, low, close) = triple_input(METADATA.name, inputs)?;
        let params = parse_options(options)?;
        let output_len = high.len().saturating_sub(params.0 - 1);
        let mut out_k = vec![0.0; output_len];
        let mut out_d = vec![0.0; output_len];
        let mut out_j = vec![0.0; output_len];

        let produced = run_kdj_batch(
            high,
            low,
            close,
            params,
            (&mut out_k, &mut out_d, &mut out_j),
        );
        debug_assert_eq!(produced, output_len);

        Ok(vec![out_k, out_d, out_j])
    }

    fn run_in_place(
        &self,
        inputs: &[&[Real]],
        options: &[Real],
        outputs: &mut [&mut [Real]],
    ) -> Result<usize, IndicatorError> {
        let (high, low, close) = triple_input(METADATA.name, inputs)?;
        let params = parse_options(options)?;
        let output_len = high.len().saturating_sub(params.0 - 1);
        validate_output_slices(&METADATA, outputs, 3)?;
        ensure_output_len(&METADATA, outputs[0].len(), output_len, 0)?;
        ensure_output_len(&METADATA, outputs[1].len(), output_len, 1)?;
        ensure_output_len(&METADATA, outputs[2].len(), output_len, 2)?;
        let (first, rest) = outputs.split_at_mut(1);
        let (second, third) = rest.split_at_mut(1);
        Ok(run_kdj_batch(
            high,
            low,
            close,
            params,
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
        Ok(Some(Box::new(KdjStream::new(options)?)))
    }
}

fn run_kdj_batch(
    high: &[Real],
    low: &[Real],
    close: &[Real],
    params: (usize, usize, usize),
    outputs: (&mut [Real], &mut [Real], &mut [Real]),
) -> usize {
    let (period, k_smooth, d_smooth) = params;
    let (out_k, out_d, out_j) = outputs;
    let lookback = period - 1;
    if high.len() <= lookback {
        return 0;
    }

    let k_alpha = 1.0 / k_smooth as Real;
    let k_decay = 1.0 - k_alpha;
    let d_alpha = 1.0 / d_smooth as Real;
    let d_decay = 1.0 - d_alpha;

    let mut trail = 0usize;
    let mut maxi = 0usize;
    let mut mini = 0usize;
    let mut max = high[0];
    let mut min = low[0];
    let mut prev_k: Real = 50.0;
    let mut prev_d: Real = 50.0;
    let mut out_index = 0usize;

    for index in 0..high.len() {
        if index >= period {
            trail += 1;
        }

        let high_bar = high[index];
        if maxi < trail {
            let (next_idx, next_val) = scan_max(high, trail, index);
            maxi = next_idx;
            max = next_val;
        } else if high_bar >= max {
            maxi = index;
            max = high_bar;
        }

        let low_bar = low[index];
        if mini < trail {
            let (next_idx, next_val) = scan_min(low, trail, index);
            mini = next_idx;
            min = next_val;
        } else if low_bar <= min {
            mini = index;
            min = low_bar;
        }

        if index >= lookback {
            let range = max - min;
            let rsv = if range == 0.0 {
                50.0
            } else {
                ((close[index] - min) / range) * 100.0
            };
            let k = prev_k.mul_add(k_decay, rsv * k_alpha);
            let d = prev_d.mul_add(d_decay, k * d_alpha);
            let j = k.mul_add(3.0, -2.0 * d);
            prev_k = k;
            prev_d = d;
            out_k[out_index] = k;
            out_d[out_index] = d;
            out_j[out_index] = j;
            out_index += 1;
        }
    }

    out_index
}

#[derive(Clone)]
struct KdjStream {
    period: usize,
    k_alpha: Real,
    k_decay: Real,
    d_alpha: Real,
    d_decay: Real,
    progress: usize,
    prev_k: Real,
    prev_d: Real,
    max_queue: MonotonicQueue,
    min_queue: MonotonicQueue,
}

impl KdjStream {
    fn new(options: &[Real]) -> Result<Self, IndicatorError> {
        let (period, k_smooth, d_smooth) = parse_options(options)?;
        let k_alpha = 1.0 / k_smooth as Real;
        let d_alpha = 1.0 / d_smooth as Real;
        Ok(Self {
            period,
            k_alpha,
            k_decay: 1.0 - k_alpha,
            d_alpha,
            d_decay: 1.0 - d_alpha,
            progress: 0,
            prev_k: 50.0,
            prev_d: 50.0,
            max_queue: MonotonicQueue::new(ExtremaKind::Max),
            min_queue: MonotonicQueue::new(ExtremaKind::Min),
        })
    }

    fn update_one(&mut self, high: Real, low: Real, close: Real) -> Option<(Real, Real, Real)> {
        let index = self.progress;
        self.max_queue.push(index, high);
        self.min_queue.push(index, low);
        let window_start = index.saturating_sub(self.period.saturating_sub(1));
        self.max_queue.evict_before(window_start);
        self.min_queue.evict_before(window_start);
        self.progress += 1;

        if index + 1 < self.period {
            return None;
        }

        let max = self.max_queue.front_value();
        let min = self.min_queue.front_value();
        let range = max - min;
        let rsv = if range == 0.0 {
            50.0
        } else {
            ((close - min) / range) * 100.0
        };
        let k = self.prev_k.mul_add(self.k_decay, rsv * self.k_alpha);
        let d = self.prev_d.mul_add(self.d_decay, k * self.d_alpha);
        let j = k.mul_add(3.0, -2.0 * d);
        self.prev_k = k;
        self.prev_d = d;
        Some((k, d, j))
    }
}

impl IndicatorStream for KdjStream {
    fn metadata(&self) -> &'static IndicatorMetadata {
        &METADATA
    }

    fn progress(&self) -> usize {
        self.progress
    }

    fn feed(&mut self, inputs: &[&[Real]]) -> Result<Vec<Vec<Real>>, IndicatorError> {
        let (high, low, close) = triple_input(METADATA.name, inputs)?;
        let mut out_k = Vec::new();
        let mut out_d = Vec::new();
        let mut out_j = Vec::new();
        for ((&h, &l), &c) in high.iter().zip(low.iter()).zip(close.iter()) {
            if let Some((k, d, j)) = self.update_one(h, l, c) {
                out_k.push(k);
                out_d.push(d);
                out_j.push(j);
            }
        }
        Ok(vec![out_k, out_d, out_j])
    }
}

fn scan_max(values: &[Real], start: usize, end: usize) -> (usize, Real) {
    let mut max_index = start;
    let mut max_value = values[start];
    for (index, &value) in values.iter().enumerate().take(end + 1).skip(start + 1) {
        if value >= max_value {
            max_value = value;
            max_index = index;
        }
    }
    (max_index, max_value)
}

fn scan_min(values: &[Real], start: usize, end: usize) -> (usize, Real) {
    let mut min_index = start;
    let mut min_value = values[start];
    for (index, &value) in values.iter().enumerate().take(end + 1).skip(start + 1) {
        if value <= min_value {
            min_value = value;
            min_index = index;
        }
    }
    (min_index, min_value)
}

fn parse_options(options: &[Real]) -> Result<(usize, usize, usize), IndicatorError> {
    expect_option_count(METADATA.name, options, 3)?;
    let period = parse_usize_option(METADATA.name, options, 0, "period", 1)?;
    let k_smooth = parse_usize_option(METADATA.name, options, 1, "k_smooth", 1)?;
    let d_smooth = parse_usize_option(METADATA.name, options, 2, "d_smooth", 1)?;
    Ok((period, k_smooth, d_smooth))
}
