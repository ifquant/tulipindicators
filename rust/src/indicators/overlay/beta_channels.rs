//! TA-Lib compatibility channel overlays implemented with Tulip-style metadata.
//!
//! Channel indicators usually produce multiple price envelopes, so this file keeps the shared
//! validation and output-buffer sizing logic near the kernels.
use crate::core::error::IndicatorError;
use crate::core::indicator::{
    ensure_output_len, validate_output_slices, Indicator, IndicatorMetadata, IndicatorStream,
};
use crate::core::types::{IndicatorCategory, Real};
use crate::core::validation::{
    expect_option_count, parse_usize_option, quadruple_input, single_input, triple_input,
};
use crate::indicators::shared::{true_range, EmaState, ExtremaKind, MonotonicQueue, RingSum};
use std::collections::VecDeque;

const ABANDS_METADATA: IndicatorMetadata = IndicatorMetadata {
    name: "abands",
    full_name: "Acceleration Bands",
    category: IndicatorCategory::Overlay,
    input_names: &["high", "low", "close"],
    option_names: &["period"],
    output_names: &["lower_band", "upper_band", "middle_point"],
};

const DC_METADATA: IndicatorMetadata = IndicatorMetadata {
    name: "dc",
    full_name: "Donchian Channel",
    category: IndicatorCategory::Overlay,
    input_names: &["real"],
    option_names: &["period"],
    output_names: &["dc_lower", "dc_upper"],
};

const KC_METADATA: IndicatorMetadata = IndicatorMetadata {
    name: "kc",
    full_name: "Keltner Channel",
    category: IndicatorCategory::Overlay,
    input_names: &["high", "low", "close"],
    option_names: &["period", "multiple"],
    output_names: &["kc_lower", "kc_middle", "kc_upper"],
};

const CE_METADATA: IndicatorMetadata = IndicatorMetadata {
    name: "ce",
    full_name: "Chandelier Exit",
    category: IndicatorCategory::Overlay,
    input_names: &["high", "low", "close"],
    option_names: &["period", "coef"],
    output_names: &["ce_high", "ce_low"],
};

const PBANDS_METADATA: IndicatorMetadata = IndicatorMetadata {
    name: "pbands",
    full_name: "Projection Bands",
    category: IndicatorCategory::Overlay,
    input_names: &["high", "low", "close"],
    option_names: &["period"],
    output_names: &["pbands_lower", "pbands_upper"],
};

const PC_METADATA: IndicatorMetadata = IndicatorMetadata {
    name: "pc",
    full_name: "Price Channel",
    category: IndicatorCategory::Overlay,
    input_names: &["high", "low"],
    option_names: &["period"],
    output_names: &["pc_low", "pc_high"],
};

const VWAP_METADATA: IndicatorMetadata = IndicatorMetadata {
    name: "vwap",
    full_name: "Volume Weighted Average Price",
    category: IndicatorCategory::Overlay,
    input_names: &["high", "low", "close", "volume"],
    option_names: &["period"],
    output_names: &["vwap"],
};

#[derive(Debug, Clone, Copy)]
pub struct Abands;
#[derive(Debug, Clone, Copy)]
pub struct Dc;
#[derive(Debug, Clone, Copy)]
pub struct Kc;
#[derive(Debug, Clone, Copy)]
pub struct Ce;
#[derive(Debug, Clone, Copy)]
pub struct Pbands;
#[derive(Debug, Clone, Copy)]
pub struct Pc;
#[derive(Debug, Clone, Copy)]
pub struct Vwap;

impl Indicator for Abands {
    fn metadata(&self) -> &'static IndicatorMetadata {
        &ABANDS_METADATA
    }

    fn lookback(&self, options: &[Real]) -> Result<usize, IndicatorError> {
        Ok(parse_period(ABANDS_METADATA.name, options)? - 1)
    }

    fn run(&self, inputs: &[&[Real]], options: &[Real]) -> Result<Vec<Vec<Real>>, IndicatorError> {
        let mut stream = AbandsStream::new(options)?;
        stream.feed(inputs)
    }

    fn run_in_place(
        &self,
        inputs: &[&[Real]],
        options: &[Real],
        outputs: &mut [&mut [Real]],
    ) -> Result<usize, IndicatorError> {
        let mut stream = AbandsStream::new(options)?;
        stream.feed_in_place(inputs, outputs)
    }

    fn create_stream(
        &self,
        options: &[Real],
    ) -> Result<Option<Box<dyn IndicatorStream>>, IndicatorError> {
        Ok(Some(Box::new(AbandsStream::new(options)?)))
    }
}

impl Indicator for Dc {
    fn metadata(&self) -> &'static IndicatorMetadata {
        &DC_METADATA
    }

    fn lookback(&self, options: &[Real]) -> Result<usize, IndicatorError> {
        Ok(parse_period(DC_METADATA.name, options)? - 1)
    }

    fn run(&self, inputs: &[&[Real]], options: &[Real]) -> Result<Vec<Vec<Real>>, IndicatorError> {
        let mut stream = DcStream::new(options)?;
        stream.feed(inputs)
    }

    fn run_in_place(
        &self,
        inputs: &[&[Real]],
        options: &[Real],
        outputs: &mut [&mut [Real]],
    ) -> Result<usize, IndicatorError> {
        let mut stream = DcStream::new(options)?;
        stream.feed_in_place(inputs, outputs)
    }

    fn create_stream(
        &self,
        options: &[Real],
    ) -> Result<Option<Box<dyn IndicatorStream>>, IndicatorError> {
        Ok(Some(Box::new(DcStream::new(options)?)))
    }
}

impl Indicator for Kc {
    fn metadata(&self) -> &'static IndicatorMetadata {
        &KC_METADATA
    }

    fn lookback(&self, options: &[Real]) -> Result<usize, IndicatorError> {
        let _ = parse_period_multiplier(KC_METADATA.name, options)?;
        Ok(0)
    }

    fn run(&self, inputs: &[&[Real]], options: &[Real]) -> Result<Vec<Vec<Real>>, IndicatorError> {
        let mut stream = KcStream::new(options)?;
        stream.feed(inputs)
    }

    fn run_in_place(
        &self,
        inputs: &[&[Real]],
        options: &[Real],
        outputs: &mut [&mut [Real]],
    ) -> Result<usize, IndicatorError> {
        let mut stream = KcStream::new(options)?;
        stream.feed_in_place(inputs, outputs)
    }

    fn create_stream(
        &self,
        options: &[Real],
    ) -> Result<Option<Box<dyn IndicatorStream>>, IndicatorError> {
        Ok(Some(Box::new(KcStream::new(options)?)))
    }
}

impl Indicator for Ce {
    fn metadata(&self) -> &'static IndicatorMetadata {
        &CE_METADATA
    }

    fn lookback(&self, options: &[Real]) -> Result<usize, IndicatorError> {
        Ok(parse_period_coef(CE_METADATA.name, options)?.0 - 1)
    }

    fn run(&self, inputs: &[&[Real]], options: &[Real]) -> Result<Vec<Vec<Real>>, IndicatorError> {
        let mut stream = CeStream::new(options)?;
        stream.feed(inputs)
    }

    fn run_in_place(
        &self,
        inputs: &[&[Real]],
        options: &[Real],
        outputs: &mut [&mut [Real]],
    ) -> Result<usize, IndicatorError> {
        let mut stream = CeStream::new(options)?;
        stream.feed_in_place(inputs, outputs)
    }

    fn create_stream(
        &self,
        options: &[Real],
    ) -> Result<Option<Box<dyn IndicatorStream>>, IndicatorError> {
        Ok(Some(Box::new(CeStream::new(options)?)))
    }
}

impl Indicator for Pbands {
    fn metadata(&self) -> &'static IndicatorMetadata {
        &PBANDS_METADATA
    }

    fn lookback(&self, options: &[Real]) -> Result<usize, IndicatorError> {
        Ok(parse_period(PBANDS_METADATA.name, options)? - 1)
    }

    fn run(&self, inputs: &[&[Real]], options: &[Real]) -> Result<Vec<Vec<Real>>, IndicatorError> {
        let mut stream = PbandsStream::new(options)?;
        stream.feed(inputs)
    }

    fn run_in_place(
        &self,
        inputs: &[&[Real]],
        options: &[Real],
        outputs: &mut [&mut [Real]],
    ) -> Result<usize, IndicatorError> {
        let mut stream = PbandsStream::new(options)?;
        stream.feed_in_place(inputs, outputs)
    }

    fn create_stream(
        &self,
        options: &[Real],
    ) -> Result<Option<Box<dyn IndicatorStream>>, IndicatorError> {
        Ok(Some(Box::new(PbandsStream::new(options)?)))
    }
}

#[derive(Clone)]
struct CeStream {
    period: usize,
    coef: Real,
    progress: usize,
    atr_sum: Real,
    atr: Option<Real>,
    previous_close: Option<Real>,
    high_queue: MonotonicQueue,
    low_queue: MonotonicQueue,
}

impl CeStream {
    fn new(options: &[Real]) -> Result<Self, IndicatorError> {
        let (period, coef) = parse_period_coef(CE_METADATA.name, options)?;
        Ok(Self {
            period,
            coef,
            progress: 0,
            atr_sum: 0.0,
            atr: None,
            previous_close: None,
            high_queue: MonotonicQueue::new(ExtremaKind::Max),
            low_queue: MonotonicQueue::new(ExtremaKind::Min),
        })
    }
}

impl IndicatorStream for CeStream {
    fn metadata(&self) -> &'static IndicatorMetadata {
        &CE_METADATA
    }

    fn progress(&self) -> usize {
        self.progress
    }

    fn feed(&mut self, inputs: &[&[Real]]) -> Result<Vec<Vec<Real>>, IndicatorError> {
        let (high, _, _) = triple_input(CE_METADATA.name, inputs)?;
        let mut ce_high = vec![0.0; high.len()];
        let mut ce_low = vec![0.0; high.len()];
        let written =
            self.feed_in_place(inputs, &mut [ce_high.as_mut_slice(), ce_low.as_mut_slice()])?;
        ce_high.truncate(written);
        ce_low.truncate(written);
        Ok(vec![ce_high, ce_low])
    }

    fn feed_in_place(
        &mut self,
        inputs: &[&[Real]],
        outputs: &mut [&mut [Real]],
    ) -> Result<usize, IndicatorError> {
        let (high, low, close) = triple_input(CE_METADATA.name, inputs)?;
        validate_output_slices(&CE_METADATA, outputs, 2)?;
        let lookback = self.period - 1;
        let expected = self
            .progress
            .saturating_add(high.len())
            .saturating_sub(lookback)
            .saturating_sub(self.progress.saturating_sub(lookback));
        ensure_output_len(&CE_METADATA, outputs[0].len(), expected, 0)?;
        ensure_output_len(&CE_METADATA, outputs[1].len(), expected, 1)?;
        let (first, second) = outputs.split_at_mut(1);
        let ce_high = &mut first[0];
        let ce_low = &mut second[0];
        let mut written = 0usize;

        for ((&high_value, &low_value), &close_value) in high.iter().zip(low).zip(close) {
            self.high_queue.push(self.progress, high_value);
            self.low_queue.push(self.progress, low_value);
            let min_index = self.progress.saturating_add(1).saturating_sub(self.period);
            self.high_queue.evict_before(min_index);
            self.low_queue.evict_before(min_index);

            match (self.progress, self.previous_close, self.atr) {
                (0, _, _) => {
                    self.atr_sum = high_value - low_value;
                    if self.period == 1 {
                        let atr = self.atr_sum;
                        self.atr = Some(atr);
                        ce_high[written] = self.high_queue.front_value() - self.coef * atr;
                        ce_low[written] = self.low_queue.front_value() + self.coef * atr;
                        written += 1;
                    }
                }
                (_, Some(previous_close), None) => {
                    self.atr_sum += true_range(high_value, low_value, previous_close);
                    if self.progress + 1 == self.period {
                        let atr = self.atr_sum / self.period as Real;
                        self.atr = Some(atr);
                        ce_high[written] = self.high_queue.front_value() - self.coef * atr;
                        ce_low[written] = self.low_queue.front_value() + self.coef * atr;
                        written += 1;
                    }
                }
                (_, Some(previous_close), Some(current_atr)) => {
                    let tr = true_range(high_value, low_value, previous_close);
                    let period = self.period as Real;
                    let atr = current_atr * (period - 1.0) / period + tr / period;
                    self.atr = Some(atr);
                    ce_high[written] = self.high_queue.front_value() - self.coef * atr;
                    ce_low[written] = self.low_queue.front_value() + self.coef * atr;
                    written += 1;
                }
                _ => unreachable!("previous close should exist after the first sample"),
            }

            self.previous_close = Some(close_value);
            self.progress += 1;
        }

        Ok(written)
    }
}

impl Indicator for Pc {
    fn metadata(&self) -> &'static IndicatorMetadata {
        &PC_METADATA
    }

    fn lookback(&self, options: &[Real]) -> Result<usize, IndicatorError> {
        Ok(parse_period(PC_METADATA.name, options)? - 1)
    }

    fn run(&self, inputs: &[&[Real]], options: &[Real]) -> Result<Vec<Vec<Real>>, IndicatorError> {
        let mut stream = PcStream::new(options)?;
        stream.feed(inputs)
    }

    fn run_in_place(
        &self,
        inputs: &[&[Real]],
        options: &[Real],
        outputs: &mut [&mut [Real]],
    ) -> Result<usize, IndicatorError> {
        let mut stream = PcStream::new(options)?;
        stream.feed_in_place(inputs, outputs)
    }

    fn create_stream(
        &self,
        options: &[Real],
    ) -> Result<Option<Box<dyn IndicatorStream>>, IndicatorError> {
        Ok(Some(Box::new(PcStream::new(options)?)))
    }
}

impl Indicator for Vwap {
    fn metadata(&self) -> &'static IndicatorMetadata {
        &VWAP_METADATA
    }

    fn lookback(&self, options: &[Real]) -> Result<usize, IndicatorError> {
        Ok(parse_period(VWAP_METADATA.name, options)? - 1)
    }

    fn run(&self, inputs: &[&[Real]], options: &[Real]) -> Result<Vec<Vec<Real>>, IndicatorError> {
        let mut stream = VwapStream::new(options)?;
        stream.feed(inputs)
    }

    fn run_in_place(
        &self,
        inputs: &[&[Real]],
        options: &[Real],
        outputs: &mut [&mut [Real]],
    ) -> Result<usize, IndicatorError> {
        let mut stream = VwapStream::new(options)?;
        stream.feed_in_place(inputs, outputs)
    }

    fn create_stream(
        &self,
        options: &[Real],
    ) -> Result<Option<Box<dyn IndicatorStream>>, IndicatorError> {
        Ok(Some(Box::new(VwapStream::new(options)?)))
    }
}

#[derive(Clone)]
struct AbandsStream {
    period: usize,
    progress: usize,
    adjusted_highs: RingSum,
    adjusted_lows: RingSum,
    closes: RingSum,
}

impl AbandsStream {
    fn new(options: &[Real]) -> Result<Self, IndicatorError> {
        let period = parse_period(ABANDS_METADATA.name, options)?;
        Ok(Self {
            period,
            progress: 0,
            adjusted_highs: RingSum::new(period),
            adjusted_lows: RingSum::new(period),
            closes: RingSum::new(period),
        })
    }
}

impl IndicatorStream for AbandsStream {
    fn metadata(&self) -> &'static IndicatorMetadata {
        &ABANDS_METADATA
    }

    fn progress(&self) -> usize {
        self.progress
    }

    fn feed(&mut self, inputs: &[&[Real]]) -> Result<Vec<Vec<Real>>, IndicatorError> {
        let (high, _, _) = triple_input(ABANDS_METADATA.name, inputs)?;
        let mut lower = vec![0.0; high.len()];
        let mut upper = vec![0.0; high.len()];
        let mut middle = vec![0.0; high.len()];
        let written = self.feed_in_place(
            inputs,
            &mut [
                lower.as_mut_slice(),
                upper.as_mut_slice(),
                middle.as_mut_slice(),
            ],
        )?;
        lower.truncate(written);
        upper.truncate(written);
        middle.truncate(written);
        Ok(vec![lower, upper, middle])
    }

    fn feed_in_place(
        &mut self,
        inputs: &[&[Real]],
        outputs: &mut [&mut [Real]],
    ) -> Result<usize, IndicatorError> {
        let (high, low, close) = triple_input(ABANDS_METADATA.name, inputs)?;
        validate_output_slices(&ABANDS_METADATA, outputs, 3)?;
        let lookback = self.period - 1;
        let expected = self
            .progress
            .saturating_add(high.len())
            .saturating_sub(lookback)
            .saturating_sub(self.progress.saturating_sub(lookback));
        ensure_output_len(&ABANDS_METADATA, outputs[0].len(), expected, 0)?;
        ensure_output_len(&ABANDS_METADATA, outputs[1].len(), expected, 1)?;
        ensure_output_len(&ABANDS_METADATA, outputs[2].len(), expected, 2)?;
        let (s0, rest) = outputs.split_at_mut(1);
        let (s1, s2) = rest.split_at_mut(1);
        let lower = &mut s0[0];
        let upper = &mut s1[0];
        let middle = &mut s2[0];
        let mut written = 0usize;

        for ((&high_value, &low_value), &close_value) in high.iter().zip(low).zip(close) {
            let mult = 4.0 * (high_value - low_value) / (high_value + low_value);
            self.adjusted_highs.push((1.0 + mult) * high_value);
            self.adjusted_lows.push((1.0 - mult) * low_value);
            self.closes.push(close_value);

            if self.adjusted_highs.is_full() {
                let period = self.period as Real;
                lower[written] = self.adjusted_lows.sum / period;
                upper[written] = self.adjusted_highs.sum / period;
                middle[written] = self.closes.sum / period;
                written += 1;
            }

            self.progress += 1;
        }

        Ok(written)
    }
}

#[derive(Clone)]
struct DcStream {
    period: usize,
    progress: usize,
    max_queue: MonotonicQueue,
    min_queue: MonotonicQueue,
}

impl DcStream {
    fn new(options: &[Real]) -> Result<Self, IndicatorError> {
        Ok(Self {
            period: parse_period(DC_METADATA.name, options)?,
            progress: 0,
            max_queue: MonotonicQueue::new(ExtremaKind::Max),
            min_queue: MonotonicQueue::new(ExtremaKind::Min),
        })
    }
}

impl IndicatorStream for DcStream {
    fn metadata(&self) -> &'static IndicatorMetadata {
        &DC_METADATA
    }

    fn progress(&self) -> usize {
        self.progress
    }

    fn feed(&mut self, inputs: &[&[Real]]) -> Result<Vec<Vec<Real>>, IndicatorError> {
        let input = single_input(DC_METADATA.name, inputs)?;
        let mut lower = vec![0.0; input.len()];
        let mut upper = vec![0.0; input.len()];
        let written =
            self.feed_in_place(inputs, &mut [lower.as_mut_slice(), upper.as_mut_slice()])?;
        lower.truncate(written);
        upper.truncate(written);
        Ok(vec![lower, upper])
    }

    fn feed_in_place(
        &mut self,
        inputs: &[&[Real]],
        outputs: &mut [&mut [Real]],
    ) -> Result<usize, IndicatorError> {
        let input = single_input(DC_METADATA.name, inputs)?;
        validate_output_slices(&DC_METADATA, outputs, 2)?;
        let lookback = self.period - 1;
        let expected = self
            .progress
            .saturating_add(input.len())
            .saturating_sub(lookback)
            .saturating_sub(self.progress.saturating_sub(lookback));
        ensure_output_len(&DC_METADATA, outputs[0].len(), expected, 0)?;
        ensure_output_len(&DC_METADATA, outputs[1].len(), expected, 1)?;
        let (first, second) = outputs.split_at_mut(1);
        let lower = &mut first[0];
        let upper = &mut second[0];
        let mut written = 0usize;

        for &sample in input {
            self.max_queue.push(self.progress, sample);
            self.min_queue.push(self.progress, sample);
            let min_index = self.progress.saturating_add(1).saturating_sub(self.period);
            self.max_queue.evict_before(min_index);
            self.min_queue.evict_before(min_index);

            if self.progress + 1 >= self.period {
                lower[written] = self.min_queue.front_value();
                upper[written] = self.max_queue.front_value();
                written += 1;
            }

            self.progress += 1;
        }

        Ok(written)
    }
}

#[derive(Clone)]
struct KcStream {
    progress: usize,
    multiplier: Real,
    price_ema: EmaState,
    tr_ema: EmaState,
    previous_close: Option<Real>,
}

impl KcStream {
    fn new(options: &[Real]) -> Result<Self, IndicatorError> {
        let (period, multiplier) = parse_period_multiplier(KC_METADATA.name, options)?;
        Ok(Self {
            progress: 0,
            multiplier,
            price_ema: EmaState::new(2.0 / (period as Real + 1.0)),
            tr_ema: EmaState::new(2.0 / (period as Real + 1.0)),
            previous_close: None,
        })
    }
}

impl IndicatorStream for KcStream {
    fn metadata(&self) -> &'static IndicatorMetadata {
        &KC_METADATA
    }

    fn progress(&self) -> usize {
        self.progress
    }

    fn feed(&mut self, inputs: &[&[Real]]) -> Result<Vec<Vec<Real>>, IndicatorError> {
        let (high, _, _) = triple_input(KC_METADATA.name, inputs)?;
        let mut lower = vec![0.0; high.len()];
        let mut middle = vec![0.0; high.len()];
        let mut upper = vec![0.0; high.len()];
        let written = self.feed_in_place(
            inputs,
            &mut [
                lower.as_mut_slice(),
                middle.as_mut_slice(),
                upper.as_mut_slice(),
            ],
        )?;
        lower.truncate(written);
        middle.truncate(written);
        upper.truncate(written);
        Ok(vec![lower, middle, upper])
    }

    fn feed_in_place(
        &mut self,
        inputs: &[&[Real]],
        outputs: &mut [&mut [Real]],
    ) -> Result<usize, IndicatorError> {
        let (high, low, close) = triple_input(KC_METADATA.name, inputs)?;
        validate_output_slices(&KC_METADATA, outputs, 3)?;
        ensure_output_len(&KC_METADATA, outputs[0].len(), close.len(), 0)?;
        ensure_output_len(&KC_METADATA, outputs[1].len(), close.len(), 1)?;
        ensure_output_len(&KC_METADATA, outputs[2].len(), close.len(), 2)?;
        let (s0, rest) = outputs.split_at_mut(1);
        let (s1, s2) = rest.split_at_mut(1);
        let lower = &mut s0[0];
        let middle = &mut s1[0];
        let upper = &mut s2[0];
        let mut written = 0usize;

        for ((&high_value, &low_value), &close_value) in high.iter().zip(low).zip(close) {
            let price_ema = self.price_ema.feed(close_value);
            let tr_value = match self.previous_close {
                Some(previous_close) => true_range(high_value, low_value, previous_close),
                None => high_value - low_value,
            };
            let tr_ema = self.tr_ema.feed(tr_value);

            lower[written] = price_ema - self.multiplier * tr_ema;
            middle[written] = price_ema;
            upper[written] = price_ema + self.multiplier * tr_ema;
            written += 1;

            self.previous_close = Some(close_value);
            self.progress += 1;
        }

        Ok(written)
    }
}

#[derive(Clone)]
struct PbandsStream {
    progress: usize,
    state: RegressionSlopeState,
    highs: VecDeque<Real>,
    lows: VecDeque<Real>,
}

impl PbandsStream {
    fn new(options: &[Real]) -> Result<Self, IndicatorError> {
        let period = parse_period(PBANDS_METADATA.name, options)?;
        Ok(Self {
            progress: 0,
            state: RegressionSlopeState::new(period),
            highs: VecDeque::with_capacity(period),
            lows: VecDeque::with_capacity(period),
        })
    }
}

impl IndicatorStream for PbandsStream {
    fn metadata(&self) -> &'static IndicatorMetadata {
        &PBANDS_METADATA
    }

    fn progress(&self) -> usize {
        self.progress
    }

    fn feed(&mut self, inputs: &[&[Real]]) -> Result<Vec<Vec<Real>>, IndicatorError> {
        let (high, _, _) = triple_input(PBANDS_METADATA.name, inputs)?;
        let mut lower = vec![0.0; high.len()];
        let mut upper = vec![0.0; high.len()];
        let written =
            self.feed_in_place(inputs, &mut [lower.as_mut_slice(), upper.as_mut_slice()])?;
        lower.truncate(written);
        upper.truncate(written);
        Ok(vec![lower, upper])
    }

    fn feed_in_place(
        &mut self,
        inputs: &[&[Real]],
        outputs: &mut [&mut [Real]],
    ) -> Result<usize, IndicatorError> {
        let (high, low, close) = triple_input(PBANDS_METADATA.name, inputs)?;
        validate_output_slices(&PBANDS_METADATA, outputs, 2)?;
        let lookback = self.state.period - 1;
        let expected = self
            .progress
            .saturating_add(high.len())
            .saturating_sub(lookback)
            .saturating_sub(self.progress.saturating_sub(lookback));
        ensure_output_len(&PBANDS_METADATA, outputs[0].len(), expected, 0)?;
        ensure_output_len(&PBANDS_METADATA, outputs[1].len(), expected, 1)?;
        let (first, second) = outputs.split_at_mut(1);
        let lower = &mut first[0];
        let upper = &mut second[0];
        let mut written = 0usize;

        for ((&high_value, &low_value), &close_value) in high.iter().zip(low).zip(close) {
            if self.highs.len() == self.state.period {
                self.highs.pop_front();
                self.lows.pop_front();
            }
            self.highs.push_back(high_value);
            self.lows.push_back(low_value);

            if let Some(slope) = self.state.feed(close_value) {
                let mut max_value = *self.highs.back().expect("high window should exist");
                let mut min_value = *self.lows.back().expect("low window should exist");

                for offset in 1..self.state.period {
                    let high_candidate =
                        self.highs[self.state.period - 1 - offset] + offset as Real * slope;
                    if high_candidate > max_value {
                        max_value = high_candidate;
                    }

                    let low_candidate =
                        self.lows[self.state.period - 1 - offset] + offset as Real * slope;
                    if low_candidate < min_value {
                        min_value = low_candidate;
                    }
                }

                lower[written] = min_value;
                upper[written] = max_value;
                written += 1;
            }

            self.progress += 1;
        }

        Ok(written)
    }
}

#[derive(Clone)]
struct PcStream {
    period: usize,
    progress: usize,
    high_queue: MonotonicQueue,
    low_queue: MonotonicQueue,
}

impl PcStream {
    fn new(options: &[Real]) -> Result<Self, IndicatorError> {
        Ok(Self {
            period: parse_period(PC_METADATA.name, options)?,
            progress: 0,
            high_queue: MonotonicQueue::new(ExtremaKind::Max),
            low_queue: MonotonicQueue::new(ExtremaKind::Min),
        })
    }
}

impl IndicatorStream for PcStream {
    fn metadata(&self) -> &'static IndicatorMetadata {
        &PC_METADATA
    }

    fn progress(&self) -> usize {
        self.progress
    }

    fn feed(&mut self, inputs: &[&[Real]]) -> Result<Vec<Vec<Real>>, IndicatorError> {
        let (high, _) = crate::core::validation::double_input(PC_METADATA.name, inputs)?;
        let mut low_output = vec![0.0; high.len()];
        let mut high_output = vec![0.0; high.len()];
        let written = self.feed_in_place(
            inputs,
            &mut [low_output.as_mut_slice(), high_output.as_mut_slice()],
        )?;
        low_output.truncate(written);
        high_output.truncate(written);
        Ok(vec![low_output, high_output])
    }

    fn feed_in_place(
        &mut self,
        inputs: &[&[Real]],
        outputs: &mut [&mut [Real]],
    ) -> Result<usize, IndicatorError> {
        let (high, low) = crate::core::validation::double_input(PC_METADATA.name, inputs)?;
        validate_output_slices(&PC_METADATA, outputs, 2)?;
        let lookback = self.period - 1;
        let expected = self
            .progress
            .saturating_add(high.len())
            .saturating_sub(lookback)
            .saturating_sub(self.progress.saturating_sub(lookback));
        ensure_output_len(&PC_METADATA, outputs[0].len(), expected, 0)?;
        ensure_output_len(&PC_METADATA, outputs[1].len(), expected, 1)?;
        let (first, second) = outputs.split_at_mut(1);
        let low_output = &mut first[0];
        let high_output = &mut second[0];
        let mut written = 0usize;

        for (&high_value, &low_value) in high.iter().zip(low) {
            self.high_queue.push(self.progress, high_value);
            self.low_queue.push(self.progress, low_value);
            let min_index = self.progress.saturating_add(1).saturating_sub(self.period);
            self.high_queue.evict_before(min_index);
            self.low_queue.evict_before(min_index);

            if self.progress + 1 >= self.period {
                low_output[written] = self.low_queue.front_value();
                high_output[written] = self.high_queue.front_value();
                written += 1;
            }

            self.progress += 1;
        }

        Ok(written)
    }
}

#[derive(Clone)]
struct VwapStream {
    progress: usize,
    numerator: RingSum,
    denominator: RingSum,
}

impl VwapStream {
    fn new(options: &[Real]) -> Result<Self, IndicatorError> {
        let period = parse_period(VWAP_METADATA.name, options)?;
        Ok(Self {
            progress: 0,
            numerator: RingSum::new(period),
            denominator: RingSum::new(period),
        })
    }
}

impl IndicatorStream for VwapStream {
    fn metadata(&self) -> &'static IndicatorMetadata {
        &VWAP_METADATA
    }

    fn progress(&self) -> usize {
        self.progress
    }

    fn feed(&mut self, inputs: &[&[Real]]) -> Result<Vec<Vec<Real>>, IndicatorError> {
        let (high, _, _, _) = quadruple_input(VWAP_METADATA.name, inputs)?;
        let mut output = vec![0.0; high.len()];
        let written = self.feed_in_place(inputs, &mut [output.as_mut_slice()])?;
        output.truncate(written);
        Ok(vec![output])
    }

    fn feed_in_place(
        &mut self,
        inputs: &[&[Real]],
        outputs: &mut [&mut [Real]],
    ) -> Result<usize, IndicatorError> {
        let (high, low, close, volume) = quadruple_input(VWAP_METADATA.name, inputs)?;
        validate_output_slices(&VWAP_METADATA, outputs, 1)?;
        let lookback = self.numerator.capacity() - 1;
        let expected = self
            .progress
            .saturating_add(high.len())
            .saturating_sub(lookback)
            .saturating_sub(self.progress.saturating_sub(lookback));
        ensure_output_len(&VWAP_METADATA, outputs[0].len(), expected, 0)?;

        let out = &mut outputs[0];
        let mut written = 0usize;
        for (((&high_value, &low_value), &close_value), &volume_value) in
            high.iter().zip(low).zip(close).zip(volume)
        {
            let typical_price = (high_value + low_value + close_value) / 3.0;
            self.numerator.push(typical_price * volume_value);
            self.denominator.push(volume_value);

            if self.numerator.is_full() {
                out[written] = self.numerator.sum / self.denominator.sum;
                written += 1;
            }

            self.progress += 1;
        }

        Ok(written)
    }
}

#[derive(Debug, Clone)]
struct RegressionSlopeState {
    period: usize,
    x_sum: Real,
    inv_denom: Real,
    values: Vec<Real>,
    cursor: usize,
    len: usize,
    y_sum: Real,
    xy_sum: Real,
}

impl RegressionSlopeState {
    fn new(period: usize) -> Self {
        let x_sum = (period * (period + 1) / 2) as Real;
        let x2_sum = (period * (period + 1) * (2 * period + 1) / 6) as Real;
        let denom = period as Real * x2_sum - x_sum * x_sum;
        Self {
            period,
            x_sum,
            inv_denom: 1.0 / denom,
            values: vec![0.0; period],
            cursor: 0,
            len: 0,
            y_sum: 0.0,
            xy_sum: 0.0,
        }
    }

    fn feed(&mut self, sample: Real) -> Option<Real> {
        if self.len < self.period {
            self.values[self.len] = sample;
            self.y_sum += sample;
            self.xy_sum += sample * (self.len + 1) as Real;
            self.len += 1;

            if self.len < self.period {
                return None;
            }
        } else {
            let oldest = self.values[self.cursor];
            self.xy_sum = self.xy_sum - self.y_sum + sample * self.period as Real;
            self.y_sum = self.y_sum - oldest + sample;
            self.values[self.cursor] = sample;
            self.cursor = (self.cursor + 1) % self.period;
        }

        Some((self.period as Real * self.xy_sum - self.x_sum * self.y_sum) * self.inv_denom)
    }
}

fn parse_period(name: &'static str, options: &[Real]) -> Result<usize, IndicatorError> {
    expect_option_count(name, options, 1)?;
    parse_usize_option(name, options, 0, "period", 1)
}

fn parse_period_multiplier(
    name: &'static str,
    options: &[Real],
) -> Result<(usize, Real), IndicatorError> {
    expect_option_count(name, options, 2)?;
    let period = parse_usize_option(name, options, 0, "period", 1)?;
    let multiple = options[1];
    if !multiple.is_finite() || multiple < 0.0 {
        return Err(IndicatorError::InvalidOption {
            indicator: name,
            option: "multiple",
            value: multiple,
            reason: "expected a finite value >= 0",
        });
    }
    Ok((period, multiple))
}

fn parse_period_coef(
    name: &'static str,
    options: &[Real],
) -> Result<(usize, Real), IndicatorError> {
    expect_option_count(name, options, 2)?;
    let period = parse_usize_option(name, options, 0, "period", 1)?;
    let coef = options[1];
    if !coef.is_finite() {
        return Err(IndicatorError::InvalidOption {
            indicator: name,
            option: "coef",
            value: coef,
            reason: "expected a finite value",
        });
    }
    Ok((period, coef))
}
