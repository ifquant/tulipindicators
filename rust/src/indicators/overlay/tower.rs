//! Tower Line (`tower` / 宝塔线) tracks price-scale bull/bear trend reversals.
//!
//! Classic China futures Tower Line flips from bullish to bearish only when the
//! close breaks strictly below the lowest close of the preceding `reversal_bars`
//! bars (conventionally `3`), and flips back to bullish only when the close
//! breaks strictly above the highest close of the preceding `reversal_bars` bars.
//!
//! Both outputs live on the price scale so `tower` plots directly as a primary
//! overlay without distorting the price axis:
//! - `tower_line`: active close trace (`real[i]`)
//! - `tower_pivot`: active trailing reversal threshold (`prev_low` while bullish,
//!   `prev_high` while bearish), preserving `tower_line >= tower_pivot` in bullish
//!   regimes and `tower_line <= tower_pivot` in bearish regimes.

use crate::core::error::IndicatorError;
use crate::core::indicator::{
    ensure_output_len, validate_output_slices, Indicator, IndicatorMetadata, IndicatorStream,
};
use crate::core::types::{IndicatorCategory, Real};
use crate::core::validation::{expect_option_count, parse_usize_option, single_input};
use crate::indicators::shared::{ExtremaKind, MonotonicQueue};

const METADATA: IndicatorMetadata = IndicatorMetadata {
    name: "tower",
    full_name: "Tower Line (TWR)",
    category: IndicatorCategory::Overlay,
    input_names: &["real"],
    option_names: &["reversal_bars"],
    output_names: &["tower_line", "tower_pivot"],
};

/// Typed Tower Line (`TOWER`) entry point for batch and stream APIs.
#[derive(Debug, Clone, Copy)]
pub struct Tower;

impl Indicator for Tower {
    fn metadata(&self) -> &'static IndicatorMetadata {
        &METADATA
    }

    fn lookback(&self, options: &[Real]) -> Result<usize, IndicatorError> {
        parse_options(options)
    }

    fn run(&self, inputs: &[&[Real]], options: &[Real]) -> Result<Vec<Vec<Real>>, IndicatorError> {
        let input = single_input(METADATA.name, inputs)?;
        let reversal_bars = parse_options(options)?;
        let output_len = input.len().saturating_sub(reversal_bars);
        let mut line = vec![0.0; output_len];
        let mut pivot = vec![0.0; output_len];

        let produced = run_tower_batch(input, reversal_bars, (&mut line, &mut pivot));
        debug_assert_eq!(produced, output_len);
        Ok(vec![line, pivot])
    }

    fn run_in_place(
        &self,
        inputs: &[&[Real]],
        options: &[Real],
        outputs: &mut [&mut [Real]],
    ) -> Result<usize, IndicatorError> {
        let input = single_input(METADATA.name, inputs)?;
        let reversal_bars = parse_options(options)?;
        validate_output_slices(&METADATA, outputs, 2)?;
        let output_len = input.len().saturating_sub(reversal_bars);
        ensure_output_len(&METADATA, outputs[0].len(), output_len, 0)?;
        ensure_output_len(&METADATA, outputs[1].len(), output_len, 1)?;
        let (first, second) = outputs.split_at_mut(1);
        Ok(run_tower_batch(
            input,
            reversal_bars,
            (&mut first[0][..output_len], &mut second[0][..output_len]),
        ))
    }

    fn create_stream(
        &self,
        options: &[Real],
    ) -> Result<Option<Box<dyn IndicatorStream>>, IndicatorError> {
        Ok(Some(Box::new(TowerStream::new(options)?)))
    }
}

fn run_tower_batch(
    input: &[Real],
    reversal_bars: usize,
    outputs: (&mut [Real], &mut [Real]),
) -> usize {
    let (line, pivot) = outputs;
    if input.len() <= reversal_bars {
        return 0;
    }

    // Seed initial trend direction from the initial warmup window.
    let mut bullish = input[reversal_bars - 1] >= input[0];
    let mut max_queue = MonotonicQueue::new(ExtremaKind::Max);
    let mut min_queue = MonotonicQueue::new(ExtremaKind::Min);

    for (idx, &val) in input.iter().enumerate().take(reversal_bars) {
        max_queue.push(idx, val);
        min_queue.push(idx, val);
    }

    let mut out_index = 0usize;
    for (index, &close) in input.iter().enumerate().skip(reversal_bars) {
        let window_start = index - reversal_bars;
        max_queue.evict_before(window_start);
        min_queue.evict_before(window_start);

        let prev_high = max_queue.front_value();
        let prev_low = min_queue.front_value();

        if bullish {
            if close < prev_low {
                bullish = false;
            }
        } else if close > prev_high {
            bullish = true;
        }

        line[out_index] = close;
        pivot[out_index] = if bullish { prev_low } else { prev_high };
        out_index += 1;

        max_queue.push(index, close);
        min_queue.push(index, close);
    }

    out_index
}

#[derive(Clone)]
struct TowerStream {
    reversal_bars: usize,
    progress: usize,
    first_value: Real,
    bullish: bool,
    max_queue: MonotonicQueue,
    min_queue: MonotonicQueue,
}

impl TowerStream {
    fn new(options: &[Real]) -> Result<Self, IndicatorError> {
        let reversal_bars = parse_options(options)?;
        Ok(Self {
            reversal_bars,
            progress: 0,
            first_value: 0.0,
            bullish: true,
            max_queue: MonotonicQueue::new(ExtremaKind::Max),
            min_queue: MonotonicQueue::new(ExtremaKind::Min),
        })
    }

    fn update_one(&mut self, value: Real) -> Option<(Real, Real)> {
        let index = self.progress;
        self.progress += 1;

        if index == 0 {
            self.first_value = value;
        }
        if index < self.reversal_bars {
            self.max_queue.push(index, value);
            self.min_queue.push(index, value);
            if index + 1 == self.reversal_bars {
                self.bullish = value >= self.first_value;
            }
            return None;
        }

        let window_start = index - self.reversal_bars;
        self.max_queue.evict_before(window_start);
        self.min_queue.evict_before(window_start);

        let prev_high = self.max_queue.front_value();
        let prev_low = self.min_queue.front_value();

        if self.bullish {
            if value < prev_low {
                self.bullish = false;
            }
        } else if value > prev_high {
            self.bullish = true;
        }

        let active_pivot = if self.bullish { prev_low } else { prev_high };
        self.max_queue.push(index, value);
        self.min_queue.push(index, value);
        Some((value, active_pivot))
    }
}

impl IndicatorStream for TowerStream {
    fn metadata(&self) -> &'static IndicatorMetadata {
        &METADATA
    }

    fn progress(&self) -> usize {
        self.progress
    }

    fn feed(&mut self, inputs: &[&[Real]]) -> Result<Vec<Vec<Real>>, IndicatorError> {
        let input = single_input(METADATA.name, inputs)?;
        let mut line = Vec::new();
        let mut pivot = Vec::new();
        for &value in input {
            if let Some((l, p)) = self.update_one(value) {
                line.push(l);
                pivot.push(p);
            }
        }
        Ok(vec![line, pivot])
    }
}

fn parse_options(options: &[Real]) -> Result<usize, IndicatorError> {
    expect_option_count(METADATA.name, options, 1)?;
    parse_usize_option(METADATA.name, options, 0, "reversal_bars", 1)
}
