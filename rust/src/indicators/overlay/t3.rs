//! T3 moving average (`t3`) applies a six-stage EMA cascade with volume-factor coefficients.
//!
//! The final output combines the later EMA stages with precomputed coefficients after the cascade
//! has fully warmed up.
use crate::core::error::IndicatorError;
use crate::core::indicator::{
    ensure_output_len, validate_output_slices, Indicator, IndicatorMetadata, IndicatorStream,
};
use crate::core::types::{IndicatorCategory, Real};
use crate::core::validation::{expect_option_count, parse_usize_option, single_input};

const METADATA: IndicatorMetadata = IndicatorMetadata {
    name: "t3",
    full_name: "T3 Moving Average",
    category: IndicatorCategory::Overlay,
    input_names: &["real"],
    option_names: &["period", "vfactor"],
    output_names: &["t3"],
};

#[derive(Debug, Clone, Copy)]
pub struct T3;

impl Indicator for T3 {
    fn metadata(&self) -> &'static IndicatorMetadata {
        &METADATA
    }

    fn lookback(&self, options: &[Real]) -> Result<usize, IndicatorError> {
        let (period, _) = parse_options(options)?;
        Ok(6 * (period - 1))
    }

    fn run(&self, inputs: &[&[Real]], options: &[Real]) -> Result<Vec<Vec<Real>>, IndicatorError> {
        let input = single_input(METADATA.name, inputs)?;
        let (period, vfactor) = parse_options(options)?;
        let lookback = 6 * (period - 1);
        let mut output = vec![0.0; input.len().saturating_sub(lookback)];
        let produced = run_t3_batch(input, period, vfactor, &mut output);
        debug_assert_eq!(produced, output.len());
        Ok(vec![output])
    }

    fn run_in_place(
        &self,
        inputs: &[&[Real]],
        options: &[Real],
        outputs: &mut [&mut [Real]],
    ) -> Result<usize, IndicatorError> {
        let input = single_input(METADATA.name, inputs)?;
        let (period, vfactor) = parse_options(options)?;
        let output_len = input.len().saturating_sub(6 * (period - 1));
        validate_output_slices(&METADATA, outputs, 1)?;
        ensure_output_len(&METADATA, outputs[0].len(), output_len, 0)?;
        Ok(run_t3_batch(
            input,
            period,
            vfactor,
            &mut outputs[0][..output_len],
        ))
    }

    fn create_stream(
        &self,
        options: &[Real],
    ) -> Result<Option<Box<dyn IndicatorStream>>, IndicatorError> {
        Ok(Some(Box::new(T3Stream::new(options)?)))
    }
}

#[derive(Clone)]
struct T3Stream {
    period: usize,
    k: Real,
    one_minus_k: Real,
    c1: Real,
    c2: Real,
    c3: Real,
    c4: Real,
    stage: u8,
    stage_count: usize,
    temp: Real,
    e1: Real,
    e2: Real,
    e3: Real,
    e4: Real,
    e5: Real,
    e6: Real,
    progress: usize,
}

impl T3Stream {
    fn new(options: &[Real]) -> Result<Self, IndicatorError> {
        let (period, vfactor) = parse_options(options)?;
        let k = 2.0 / (period as Real + 1.0);
        let one_minus_k = 1.0 - k;
        let v2 = vfactor * vfactor;
        let c1 = -(v2 * vfactor);
        let c2 = 3.0 * (v2 - c1);
        let c3 = -6.0 * v2 - 3.0 * (vfactor - c1);
        let c4 = 1.0 + 3.0 * vfactor - c1 + 3.0 * v2;
        Ok(Self {
            period,
            k,
            one_minus_k,
            c1,
            c2,
            c3,
            c4,
            stage: 0,
            stage_count: 0,
            temp: 0.0,
            e1: 0.0,
            e2: 0.0,
            e3: 0.0,
            e4: 0.0,
            e5: 0.0,
            e6: 0.0,
            progress: 0,
        })
    }

    #[inline]
    fn current_value(&self) -> Real {
        ((self.c1 * self.e6 + self.c2 * self.e5) + self.c3 * self.e4) + self.c4 * self.e3
    }
}

impl IndicatorStream for T3Stream {
    fn metadata(&self) -> &'static IndicatorMetadata {
        &METADATA
    }

    fn progress(&self) -> usize {
        self.progress
    }

    fn feed(&mut self, inputs: &[&[Real]]) -> Result<Vec<Vec<Real>>, IndicatorError> {
        let input = single_input(METADATA.name, inputs)?;
        let mut output = vec![0.0; input.len()];
        let written = self.feed_in_place(inputs, &mut [output.as_mut_slice()])?;
        output.truncate(written);
        Ok(vec![output])
    }

    fn feed_in_place(
        &mut self,
        inputs: &[&[Real]],
        outputs: &mut [&mut [Real]],
    ) -> Result<usize, IndicatorError> {
        let input = single_input(METADATA.name, inputs)?;
        validate_output_slices(&METADATA, outputs, 1)?;
        let lookback = 6 * (self.period - 1);
        let expected = self
            .progress
            .saturating_add(input.len())
            .saturating_sub(lookback)
            .saturating_sub(self.progress.saturating_sub(lookback));
        ensure_output_len(&METADATA, outputs[0].len(), expected, 0)?;

        let period_real = self.period as Real;
        let out = &mut outputs[0];
        let mut written = 0usize;
        for &sample in input {
            self.progress += 1;
            match self.stage {
                0 => {
                    self.temp += sample;
                    self.stage_count += 1;
                    if self.stage_count == self.period {
                        self.e1 = self.temp / period_real;
                        self.temp = self.e1;
                        self.stage = 1;
                        self.stage_count = 0;
                    }
                }
                1 => {
                    self.e1 = self.k.mul_add(sample, self.one_minus_k * self.e1);
                    self.temp += self.e1;
                    self.stage_count += 1;
                    if self.stage_count == self.period - 1 {
                        self.e2 = self.temp / period_real;
                        self.temp = self.e2;
                        self.stage = 2;
                        self.stage_count = 0;
                    }
                }
                2 => {
                    self.e1 = self.k.mul_add(sample, self.one_minus_k * self.e1);
                    self.e2 = self.k.mul_add(self.e1, self.one_minus_k * self.e2);
                    self.temp += self.e2;
                    self.stage_count += 1;
                    if self.stage_count == self.period - 1 {
                        self.e3 = self.temp / period_real;
                        self.temp = self.e3;
                        self.stage = 3;
                        self.stage_count = 0;
                    }
                }
                3 => {
                    self.e1 = self.k.mul_add(sample, self.one_minus_k * self.e1);
                    self.e2 = self.k.mul_add(self.e1, self.one_minus_k * self.e2);
                    self.e3 = self.k.mul_add(self.e2, self.one_minus_k * self.e3);
                    self.temp += self.e3;
                    self.stage_count += 1;
                    if self.stage_count == self.period - 1 {
                        self.e4 = self.temp / period_real;
                        self.temp = self.e4;
                        self.stage = 4;
                        self.stage_count = 0;
                    }
                }
                4 => {
                    self.e1 = self.k.mul_add(sample, self.one_minus_k * self.e1);
                    self.e2 = self.k.mul_add(self.e1, self.one_minus_k * self.e2);
                    self.e3 = self.k.mul_add(self.e2, self.one_minus_k * self.e3);
                    self.e4 = self.k.mul_add(self.e3, self.one_minus_k * self.e4);
                    self.temp += self.e4;
                    self.stage_count += 1;
                    if self.stage_count == self.period - 1 {
                        self.e5 = self.temp / period_real;
                        self.temp = self.e5;
                        self.stage = 5;
                        self.stage_count = 0;
                    }
                }
                5 => {
                    self.e1 = self.k.mul_add(sample, self.one_minus_k * self.e1);
                    self.e2 = self.k.mul_add(self.e1, self.one_minus_k * self.e2);
                    self.e3 = self.k.mul_add(self.e2, self.one_minus_k * self.e3);
                    self.e4 = self.k.mul_add(self.e3, self.one_minus_k * self.e4);
                    self.e5 = self.k.mul_add(self.e4, self.one_minus_k * self.e5);
                    self.temp += self.e5;
                    self.stage_count += 1;
                    if self.stage_count == self.period - 1 {
                        self.e6 = self.temp / period_real;
                        self.stage = 6;
                        out[written] = self.current_value();
                        written += 1;
                    }
                }
                _ => {
                    self.e1 = self.k.mul_add(sample, self.one_minus_k * self.e1);
                    self.e2 = self.k.mul_add(self.e1, self.one_minus_k * self.e2);
                    self.e3 = self.k.mul_add(self.e2, self.one_minus_k * self.e3);
                    self.e4 = self.k.mul_add(self.e3, self.one_minus_k * self.e4);
                    self.e5 = self.k.mul_add(self.e4, self.one_minus_k * self.e5);
                    self.e6 = self.k.mul_add(self.e5, self.one_minus_k * self.e6);
                    out[written] = self.current_value();
                    written += 1;
                }
            }
        }
        Ok(written)
    }
}

pub(crate) fn run_t3_batch(
    input: &[Real],
    period: usize,
    vfactor: Real,
    output: &mut [Real],
) -> usize {
    let lookback = 6 * (period - 1);
    if input.len() <= lookback {
        return 0;
    }

    let k = 2.0 / (period as Real + 1.0);
    let one_minus_k = 1.0 - k;

    let mut today = 0usize;
    let mut temp = input[today];
    today += 1;
    for _ in 0..(period - 1) {
        temp += input[today];
        today += 1;
    }
    let mut e1 = temp / period as Real;

    temp = e1;
    for _ in 0..(period - 1) {
        e1 = k.mul_add(input[today], one_minus_k * e1);
        today += 1;
        temp += e1;
    }
    let mut e2 = temp / period as Real;

    temp = e2;
    for _ in 0..(period - 1) {
        e1 = k.mul_add(input[today], one_minus_k * e1);
        today += 1;
        e2 = k.mul_add(e1, one_minus_k * e2);
        temp += e2;
    }
    let mut e3 = temp / period as Real;

    temp = e3;
    for _ in 0..(period - 1) {
        e1 = k.mul_add(input[today], one_minus_k * e1);
        today += 1;
        e2 = k.mul_add(e1, one_minus_k * e2);
        e3 = k.mul_add(e2, one_minus_k * e3);
        temp += e3;
    }
    let mut e4 = temp / period as Real;

    temp = e4;
    for _ in 0..(period - 1) {
        e1 = k.mul_add(input[today], one_minus_k * e1);
        today += 1;
        e2 = k.mul_add(e1, one_minus_k * e2);
        e3 = k.mul_add(e2, one_minus_k * e3);
        e4 = k.mul_add(e3, one_minus_k * e4);
        temp += e4;
    }
    let mut e5 = temp / period as Real;

    temp = e5;
    for _ in 0..(period - 1) {
        e1 = k.mul_add(input[today], one_minus_k * e1);
        today += 1;
        e2 = k.mul_add(e1, one_minus_k * e2);
        e3 = k.mul_add(e2, one_minus_k * e3);
        e4 = k.mul_add(e3, one_minus_k * e4);
        e5 = k.mul_add(e4, one_minus_k * e5);
        temp += e5;
    }
    let mut e6 = temp / period as Real;

    let v2 = vfactor * vfactor;
    let c1 = -(v2 * vfactor);
    let c2 = 3.0 * (v2 - c1);
    let c3 = -6.0 * v2 - 3.0 * (vfactor - c1);
    let c4 = 1.0 + 3.0 * vfactor - c1 + 3.0 * v2;

    let mut out_index = 0usize;
    output[out_index] = ((c1 * e6 + c2 * e5) + c3 * e4) + c4 * e3;
    out_index += 1;

    while today < input.len() {
        e1 = k.mul_add(input[today], one_minus_k * e1);
        today += 1;
        e2 = k.mul_add(e1, one_minus_k * e2);
        e3 = k.mul_add(e2, one_minus_k * e3);
        e4 = k.mul_add(e3, one_minus_k * e4);
        e5 = k.mul_add(e4, one_minus_k * e5);
        e6 = k.mul_add(e5, one_minus_k * e6);
        output[out_index] = ((c1 * e6 + c2 * e5) + c3 * e4) + c4 * e3;
        out_index += 1;
    }

    out_index
}

fn parse_options(options: &[Real]) -> Result<(usize, Real), IndicatorError> {
    expect_option_count(METADATA.name, options, 2)?;
    let period = parse_usize_option(METADATA.name, options, 0, "period", 2)?;
    let vfactor = options[1];
    if !vfactor.is_finite() || !(0.0..=1.0).contains(&vfactor) {
        return Err(IndicatorError::InvalidOption {
            indicator: METADATA.name,
            option: "vfactor",
            value: vfactor,
            reason: "expected a finite value between 0 and 1",
        });
    }
    Ok((period, vfactor))
}
