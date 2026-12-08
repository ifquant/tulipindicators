//! Shared zero-allocation low-level streaming and slice kernels for `alpha2` and `tradeblazer`.
//!
//! These primitives extract the exact mathematical kernels reused across CTA backtesting,
//! live strategy evaluators, and the TradeBlazer script interpreter so every consumer
//! executes one canonical, tested implementation:
//!
//! - [`EmaKernel`]: standard exponential moving average (`alpha = 2 / (n + 1)`), with
//!   `step`, `preview`, and `replace_last` for forming-bar revisions.
//! - [`CnSmaKernel`]: Chinese futures / WenHua / TBQuant 3-parameter recursive SMA
//!   `Y = (m * X + (n - m) * Y_prev) / n`.
//! - [`WildersKernel`]: Wilder's `1 / n` recursive smoother with SMA warmup.
//! - [`RollingMinMaxKernel`]: O(1)-amortized monotonic-deque rolling min/max supporting
//!   both full-window and partial-window (Donchian breakout) modes plus zero-clone O(1) preview.
//! - [`RollingStdDevKernel`] & [`slice_stddev`]: numerically stable two-pass rolling
//!   mean/variance/stddev supporting `ddof = 0` (population) and `ddof = 1` (sample).
//! - [`EwmaVolKernel`]: Carver EWMA price-change volatility with stability floor shared
//!   between batch CTA and live EWMAC evaluators.

use crate::core::types::Real;
use std::collections::VecDeque;

/// Standard exponential moving average kernel (`alpha = 2 / (period + 1)`).
///
/// Tracks both the current EMA and the prior bar's EMA so callers can perform
/// non-mutating previews ([`Self::preview`]) or in-place forming-bar revisions
/// ([`Self::replace_last`]) with zero heap allocations.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EmaKernel {
    alpha: Real,
    prev: Option<Real>,
    current: Option<Real>,
}

impl EmaKernel {
    /// Construct an EMA kernel with smoothing factor `2 / (period.max(1) + 1)`.
    #[inline]
    pub fn new(period: usize) -> Self {
        let span = period.max(1) as Real;
        Self::with_alpha(2.0 / (span + 1.0))
    }

    /// Construct an EMA kernel with an explicit smoothing factor `alpha`.
    #[inline]
    pub const fn with_alpha(alpha: Real) -> Self {
        Self {
            alpha,
            prev: None,
            current: None,
        }
    }

    /// Construct an EMA kernel pre-seeded with an initial value.
    #[inline]
    pub fn seeded(period: usize, initial: Real) -> Self {
        let mut kernel = Self::new(period);
        kernel.current = Some(initial);
        kernel
    }

    /// Smoothing factor `alpha`.
    #[inline]
    pub const fn alpha(&self) -> Real {
        self.alpha
    }

    /// Latest committed EMA value, if initialized.
    #[inline]
    pub const fn value(&self) -> Option<Real> {
        self.current
    }

    /// Previous committed EMA value before the latest `step`, if any.
    #[inline]
    pub const fn prev_value(&self) -> Option<Real> {
        self.prev
    }

    /// Reset all state back to uninitialized.
    #[inline]
    pub fn reset(&mut self) {
        self.prev = None;
        self.current = None;
    }

    /// Preview the next EMA value for `sample` without mutating internal state.
    #[inline]
    pub fn preview(&self, sample: Real) -> Real {
        match self.current {
            Some(cur) => self.alpha * sample + (1.0 - self.alpha) * cur,
            None => sample,
        }
    }

    /// Commit `sample`, advancing both `prev` and `current` in O(1).
    #[inline]
    pub fn step(&mut self, sample: Real) -> Real {
        let next = self.preview(sample);
        self.prev = self.current;
        self.current = Some(next);
        next
    }

    /// Recompute the latest bar from `prev` (for in-place forming-bar updates)
    /// without shifting `prev` forward.
    #[inline]
    pub fn replace_last(&mut self, sample: Real) -> Real {
        let next = match self.prev {
            Some(prior) => self.alpha * sample + (1.0 - self.alpha) * prior,
            None => sample,
        };
        self.current = Some(next);
        next
    }

    /// Evaluate standard EMA across `input` into `out` (`out.len() >= input.len()`).
    pub fn run_slice(input: &[Real], period: usize, out: &mut [Real]) -> usize {
        let mut kernel = Self::new(period);
        for (dst, &sample) in out.iter_mut().zip(input.iter()) {
            *dst = kernel.step(sample);
        }
        input.len().min(out.len())
    }

    /// Evaluate standard EMA across `input` and return a newly allocated `Vec<Real>`.
    pub fn eval_vec(input: &[Real], period: usize) -> Vec<Real> {
        let mut out = vec![0.0; input.len()];
        Self::run_slice(input, period, &mut out);
        out
    }
}

/// Chinese futures / WenHua / TBQuant 3-parameter recursive SMA kernel:
/// `Y_t = (m * X_t + (n - m) * Y_{t-1}) / n`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CnSmaKernel {
    n: Real,
    m: Real,
    prev: Option<Real>,
    current: Option<Real>,
}

impl CnSmaKernel {
    /// Construct a recursive Chinese SMA kernel (`period >= 1`, `weight` clamped to `[0.01, n]`).
    ///
    /// Seeds on the first sample `X_0`, matching TBQuant / WenHua `SMA(X, N, M)`.
    #[inline]
    pub fn new(period: usize, weight: Real) -> Self {
        let n = period.max(1) as Real;
        let m = weight.clamp(0.01, n);
        Self {
            n,
            m,
            prev: None,
            current: None,
        }
    }

    /// Construct a recursive Chinese SMA kernel pre-seeded with `seed` (e.g. `50.0` for KDJ).
    #[inline]
    pub fn with_seed(period: usize, weight: Real, seed: Real) -> Self {
        let mut kernel = Self::new(period, weight);
        kernel.current = Some(seed);
        kernel
    }

    /// Period parameter `N`.
    #[inline]
    pub const fn period_real(&self) -> Real {
        self.n
    }

    /// Clamped weight parameter `M`.
    #[inline]
    pub const fn weight(&self) -> Real {
        self.m
    }

    /// Latest committed smoothed value, if initialized.
    #[inline]
    pub const fn value(&self) -> Option<Real> {
        self.current
    }

    /// Previous committed smoothed value before the latest `step`, if any.
    #[inline]
    pub const fn prev_value(&self) -> Option<Real> {
        self.prev
    }

    /// Reset state back to uninitialized.
    #[inline]
    pub fn reset(&mut self) {
        self.prev = None;
        self.current = None;
    }

    /// Preview the next smoothed value for `sample` without mutating state.
    #[inline]
    pub fn preview(&self, sample: Real) -> Real {
        match self.current {
            Some(cur) => (self.m * sample + (self.n - self.m) * cur) / self.n,
            None => sample,
        }
    }

    /// Commit `sample`, advancing both `prev` and `current` in O(1).
    #[inline]
    pub fn step(&mut self, sample: Real) -> Real {
        let next = self.preview(sample);
        self.prev = self.current;
        self.current = Some(next);
        next
    }

    /// Recompute the latest bar from `prev` (for in-place forming-bar updates)
    /// without advancing `prev`.
    #[inline]
    pub fn replace_last(&mut self, sample: Real) -> Real {
        let next = match self.prev {
            Some(prior) => (self.m * sample + (self.n - self.m) * prior) / self.n,
            None => sample,
        };
        self.current = Some(next);
        next
    }

    /// Evaluate Chinese recursive SMA across `input` into `out`.
    pub fn run_slice(input: &[Real], period: usize, weight: Real, out: &mut [Real]) -> usize {
        let mut kernel = Self::new(period, weight);
        for (dst, &sample) in out.iter_mut().zip(input.iter()) {
            *dst = kernel.step(sample);
        }
        input.len().min(out.len())
    }

    /// Evaluate Chinese recursive SMA across `input` and return the final value (`0.0` if empty).
    pub fn eval_last(input: &[Real], period: usize, weight: Real) -> Real {
        if input.is_empty() || period == 0 {
            return 0.0;
        }
        let mut kernel = Self::new(period, weight);
        let mut last = 0.0;
        for &sample in input {
            last = kernel.step(sample);
        }
        last
    }
}

/// Wilder's `1 / n` recursive smoothing kernel with initial SMA warmup over `period` samples.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WildersKernel {
    period: usize,
    count: usize,
    sum: Real,
    current: Option<Real>,
}

impl WildersKernel {
    /// Construct a Wilder smoother for `period >= 1`.
    #[inline]
    pub fn new(period: usize) -> Self {
        Self {
            period: period.max(1),
            count: 0,
            sum: 0.0,
            current: None,
        }
    }

    /// Configured smoothing period.
    #[inline]
    pub const fn period(&self) -> usize {
        self.period
    }

    /// Latest committed value, or `None` while warming up.
    #[inline]
    pub const fn value(&self) -> Option<Real> {
        self.current
    }

    /// Returns `true` once warmup has completed.
    #[inline]
    pub const fn is_ready(&self) -> bool {
        self.current.is_some()
    }

    /// Reset all accumulated state.
    #[inline]
    pub fn reset(&mut self) {
        self.count = 0;
        self.sum = 0.0;
        self.current = None;
    }

    /// Preview the next Wilder smoothed value without mutating state.
    #[inline]
    pub fn preview(&self, sample: Real) -> Option<Real> {
        if self.count < self.period {
            if self.count + 1 == self.period {
                Some((self.sum + sample) / self.period as Real)
            } else {
                None
            }
        } else {
            let cur = self.current?;
            Some((sample - cur) / self.period as Real + cur)
        }
    }

    /// Commit one sample, returning `Some(value)` once `period` samples have been observed.
    #[inline]
    pub fn step(&mut self, sample: Real) -> Option<Real> {
        if self.count < self.period {
            self.sum += sample;
            self.count += 1;
            if self.count == self.period {
                let value = self.sum / self.period as Real;
                self.current = Some(value);
                return Some(value);
            }
            return None;
        }
        let cur = self.current.expect("wilders kernel should be initialized");
        let next = (sample - cur) / self.period as Real + cur;
        self.current = Some(next);
        self.count += 1;
        Some(next)
    }
}

/// O(1)-amortized monotonic-deque rolling minimum and maximum kernel.
///
/// Supports both full-window queries ([`Self::step`] / [`Self::preview`]) and
/// partial-window queries starting from bar 0 ([`Self::step_partial`] / [`Self::preview_partial`],
/// e.g. for O(N) Donchian channel breakout rules).
#[derive(Debug, Clone)]
pub struct RollingMinMaxKernel {
    period: usize,
    count: usize,
    min_deque: VecDeque<(usize, Real)>,
    max_deque: VecDeque<(usize, Real)>,
}

impl RollingMinMaxKernel {
    /// Construct a rolling min/max kernel with window `period >= 1`.
    pub fn new(period: usize) -> Self {
        let p = period.max(1);
        Self {
            period: p,
            count: 0,
            min_deque: VecDeque::with_capacity(p.min(64)),
            max_deque: VecDeque::with_capacity(p.min(64)),
        }
    }

    /// Window length.
    #[inline]
    pub const fn period(&self) -> usize {
        self.period
    }

    /// Number of samples committed so far.
    #[inline]
    pub const fn count(&self) -> usize {
        self.count
    }

    /// Current `(min, max)` over the active window, or `None` if no samples have been pushed.
    #[inline]
    pub fn current(&self) -> Option<(Real, Real)> {
        Some((self.min_deque.front()?.1, self.max_deque.front()?.1))
    }

    /// Reset all state while preserving deque capacity.
    pub fn reset(&mut self) {
        self.count = 0;
        self.min_deque.clear();
        self.max_deque.clear();
    }

    /// Commit `sample` and return `(min, max)` over the partial-or-full window
    /// `[i.saturating_sub(period - 1)..=i]`.
    pub fn step_partial(&mut self, sample: Real) -> (Real, Real) {
        let idx = self.count;
        let min_idx = idx.saturating_add(1).saturating_sub(self.period);

        while let Some(&(_, tail)) = self.min_deque.back() {
            if sample <= tail {
                self.min_deque.pop_back();
            } else {
                break;
            }
        }
        self.min_deque.push_back((idx, sample));
        while let Some(&(front_idx, _)) = self.min_deque.front() {
            if front_idx < min_idx {
                self.min_deque.pop_front();
            } else {
                break;
            }
        }

        while let Some(&(_, tail)) = self.max_deque.back() {
            if sample >= tail {
                self.max_deque.pop_back();
            } else {
                break;
            }
        }
        self.max_deque.push_back((idx, sample));
        while let Some(&(front_idx, _)) = self.max_deque.front() {
            if front_idx < min_idx {
                self.max_deque.pop_front();
            } else {
                break;
            }
        }

        self.count += 1;
        (
            self.min_deque.front().expect("min_deque non-empty").1,
            self.max_deque.front().expect("max_deque non-empty").1,
        )
    }

    /// Commit `sample` and return `Some((min, max))` once at least `period` samples have been seen.
    #[inline]
    pub fn step(&mut self, sample: Real) -> Option<(Real, Real)> {
        let pair = self.step_partial(sample);
        (self.count >= self.period).then_some(pair)
    }

    /// Preview `(min, max)` for the next forming `sample` in O(1) without cloning or mutating.
    pub fn preview_partial(&self, sample: Real) -> (Real, Real) {
        let next_idx = self.count;
        let min_idx = next_idx.saturating_add(1).saturating_sub(self.period);

        let cur_min = self
            .min_deque
            .iter()
            .find(|&&(idx, _)| idx >= min_idx)
            .map(|&(_, val)| val);
        let cur_max = self
            .max_deque
            .iter()
            .find(|&&(idx, _)| idx >= min_idx)
            .map(|&(_, val)| val);

        let next_min = match cur_min {
            Some(v) if v < sample => v,
            _ => sample,
        };
        let next_max = match cur_max {
            Some(v) if v > sample => v,
            _ => sample,
        };
        (next_min, next_max)
    }

    /// Preview `(min, max)` for the next forming `sample`, returning `None` if window < `period`.
    #[inline]
    pub fn preview(&self, sample: Real) -> Option<(Real, Real)> {
        if self.count + 1 < self.period {
            return None;
        }
        Some(self.preview_partial(sample))
    }
}

/// Numerically stable two-pass rolling mean, variance, and standard deviation kernel.
///
/// Supports configurable degrees of freedom (`ddof = 0` for population stddev matching
/// Tulip `bbands`/`stddev`; `ddof = 1` for sample stddev matching TBQuant `StdDev`).
#[derive(Debug, Clone)]
pub struct RollingStdDevKernel {
    period: usize,
    ddof: usize,
    ring: Vec<Real>,
    cursor: usize,
    len: usize,
    sum: Real,
}

impl RollingStdDevKernel {
    /// Construct a rolling standard-deviation kernel.
    ///
    /// `period` is clamped to at least `ddof + 1` so the denominator `period - ddof` is always >= 1.
    pub fn new(period: usize, ddof: usize) -> Self {
        let p = period.max(ddof + 1);
        Self {
            period: p,
            ddof,
            ring: vec![0.0; p],
            cursor: 0,
            len: 0,
            sum: 0.0,
        }
    }

    /// Window length.
    #[inline]
    pub const fn period(&self) -> usize {
        self.period
    }

    /// Degrees-of-freedom adjustment (`0` = population, `1` = sample).
    #[inline]
    pub const fn ddof(&self) -> usize {
        self.ddof
    }

    /// Returns `true` once the ring holds `period` samples.
    #[inline]
    pub const fn is_ready(&self) -> bool {
        self.len == self.period
    }

    /// Reset internal ring state.
    pub fn reset(&mut self) {
        self.ring.fill(0.0);
        self.cursor = 0;
        self.len = 0;
        self.sum = 0.0;
    }

    /// Commit `sample`, returning `Some(stddev)` once `period` samples have been observed.
    pub fn step(&mut self, sample: Real) -> Option<Real> {
        if self.len < self.period {
            self.ring[self.cursor] = sample;
            self.sum += sample;
            self.len += 1;
            self.cursor = (self.cursor + 1) % self.period;
        } else {
            let old = self.ring[self.cursor];
            self.ring[self.cursor] = sample;
            self.sum += sample - old;
            self.cursor = (self.cursor + 1) % self.period;
        }
        self.stddev()
    }

    /// Preview the standard deviation if `sample` were appended, without mutating state.
    pub fn preview(&self, sample: Real) -> Option<Real> {
        if self.len + 1 < self.period {
            return None;
        }
        let evicted_idx = if self.len == self.period {
            Some(self.cursor)
        } else {
            None
        };
        let total = match evicted_idx {
            Some(idx) => self.sum - self.ring[idx] + sample,
            None => self.sum + sample,
        };
        let mean = total / self.period as Real;
        let mut sq_sum = (sample - mean) * (sample - mean);
        for (idx, &val) in self.ring.iter().take(self.len).enumerate() {
            if evicted_idx == Some(idx) {
                continue;
            }
            let diff = val - mean;
            sq_sum += diff * diff;
        }
        let denom = (self.period - self.ddof) as Real;
        Some((sq_sum / denom).max(0.0).sqrt())
    }

    /// Current rolling mean, or `None` during warmup.
    #[inline]
    pub fn mean(&self) -> Option<Real> {
        self.is_ready().then_some(self.sum / self.period as Real)
    }

    /// Current rolling variance (`ddof`-adjusted), or `None` during warmup.
    pub fn variance(&self) -> Option<Real> {
        if !self.is_ready() {
            return None;
        }
        let mean = self.sum / self.period as Real;
        let sq_sum: Real = self
            .ring
            .iter()
            .map(|&val| {
                let diff = val - mean;
                diff * diff
            })
            .sum();
        let denom = (self.period - self.ddof) as Real;
        Some((sq_sum / denom).max(0.0))
    }

    /// Current rolling standard deviation (`ddof`-adjusted), or `None` during warmup.
    #[inline]
    pub fn stddev(&self) -> Option<Real> {
        self.variance().map(Real::sqrt)
    }
}

/// Compute numerically stable two-pass standard deviation over a slice with configurable `ddof`
/// (`0` = population, `1` = sample). Returns `None` when `window.len() <= ddof`.
pub fn slice_stddev(window: &[Real], ddof: usize) -> Option<Real> {
    if window.len() <= ddof {
        return None;
    }
    let mean = window.iter().sum::<Real>() / window.len() as Real;
    let var = window
        .iter()
        .map(|&v| {
            let d = v - mean;
            d * d
        })
        .sum::<Real>()
        / (window.len() - ddof) as Real;
    Some(var.max(0.0).sqrt())
}

/// Carver-style EWMA price-change volatility kernel with stability floor.
///
/// Tracks exponentially weighted squared price changes (`diff = p_t - p_{t-1}`) with
/// `alpha = 2 / (span.max(2) + 1)` and floor `(price.abs() * 0.002).max(1e-6)`, shared
/// between `alpha-research::cta` batch evaluation and `alpha-research::live_rules` live O(1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EwmaVolKernel {
    alpha: Real,
    floor_ratio: Real,
    min_floor: Real,
    initial_floor: Real,
    variance: Real,
    prev_price: Option<Real>,
}

impl EwmaVolKernel {
    /// Construct a Carver EWMA price-change volatility kernel with default stability floor
    /// (`0.2%` of price, minimum `1e-6`).
    #[inline]
    pub fn new(span: usize) -> Self {
        let s = span.max(2) as Real;
        Self {
            alpha: 2.0 / (s + 1.0),
            floor_ratio: 0.002,
            min_floor: 1e-6,
            initial_floor: 1e-6,
            variance: 0.0,
            prev_price: None,
        }
    }

    /// Smoothing factor `alpha`.
    #[inline]
    pub const fn alpha(&self) -> Real {
        self.alpha
    }

    /// Latest variance estimate (squared price volatility).
    #[inline]
    pub const fn variance(&self) -> Real {
        self.variance
    }

    /// Reset kernel state back to uninitialized.
    #[inline]
    pub fn reset(&mut self) {
        self.initial_floor = self.min_floor;
        self.variance = 0.0;
        self.prev_price = None;
    }

    #[inline]
    fn floor_for(&self, price: Real) -> Real {
        (price.abs() * self.floor_ratio).max(self.min_floor)
    }

    /// Commit `price` using the fixed initial-bar stability floor (matching batch CTA `ewma_price_volatility`).
    #[inline]
    pub fn step(&mut self, price: Real) -> Real {
        match self.prev_price {
            None => {
                let floor = self.floor_for(price);
                self.initial_floor = floor;
                self.variance = floor * floor;
                self.prev_price = Some(price);
                floor
            }
            Some(prev) => {
                let diff = price - prev;
                self.variance = self.alpha * diff * diff + (1.0 - self.alpha) * self.variance;
                self.prev_price = Some(price);
                self.variance.sqrt().max(self.initial_floor)
            }
        }
    }

    /// Commit `price` using a per-bar dynamic stability floor `(price.abs() * 0.002).max(1e-6)`
    /// (matching live `LiveEwmacEvaluator`).
    #[inline]
    pub fn step_dynamic_floor(&mut self, price: Real) -> Real {
        let floor = self.floor_for(price);
        match self.prev_price {
            None => {
                self.initial_floor = floor;
                self.variance = floor * floor;
                self.prev_price = Some(price);
                floor
            }
            Some(prev) => {
                let diff = price - prev;
                self.variance = self.alpha * diff * diff + (1.0 - self.alpha) * self.variance;
                self.prev_price = Some(price);
                self.variance.sqrt().max(floor)
            }
        }
    }

    /// Non-mutating preview corresponding to [`Self::step`].
    #[inline]
    pub fn preview(&self, price: Real) -> Real {
        match self.prev_price {
            None => self.floor_for(price),
            Some(prev) => {
                let diff = price - prev;
                let var = self.alpha * diff * diff + (1.0 - self.alpha) * self.variance;
                var.sqrt().max(self.initial_floor)
            }
        }
    }

    /// Non-mutating preview corresponding to [`Self::step_dynamic_floor`].
    #[inline]
    pub fn preview_dynamic_floor(&self, price: Real) -> Real {
        let floor = self.floor_for(price);
        match self.prev_price {
            None => floor,
            Some(prev) => {
                let diff = price - prev;
                let var = self.alpha * diff * diff + (1.0 - self.alpha) * self.variance;
                var.sqrt().max(floor)
            }
        }
    }

    /// Evaluate batch EWMA price-change volatility across `prices` into a `Vec<Real>`.
    pub fn eval_vec(prices: &[Real], span: usize) -> Vec<Real> {
        let mut kernel = Self::new(span);
        let mut out = Vec::with_capacity(prices.len());
        for &price in prices {
            out.push(kernel.step(price));
        }
        out
    }
}
