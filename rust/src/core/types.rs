//! Core numeric, OHLCV, and metadata specification types shared by the public API.

use crate::core::error::IndicatorError;

/// Floating-point type used by indicator inputs, options, and outputs.
pub type Real = f64;

/// Maximum number of input series accepted by any built-in indicator.
pub const MAX_INDICATOR_INPUTS: usize = 4;

/// Maximum number of output series emitted by any built-in indicator.
pub const MAX_INDICATOR_OUTPUTS: usize = 4;

/// Broad indicator family used in metadata and registry lookups.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub enum IndicatorCategory {
    /// Indicators that sit on top of the price series, such as moving averages and bands.
    Overlay,
    /// Directional, momentum, volatility, and trend indicators.
    Indicator,
    /// Pure math transforms that operate on one or more numeric series.
    Math,
    /// Single-series transforms with minimal input structure.
    Simple,
    /// Indicators that compare or combine multiple series.
    Comparative,
}

/// Typed input series slot expected by an indicator (replaces fragile string matching).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub enum InputSlot {
    /// Bar open price.
    Open,
    /// Bar high price.
    High,
    /// Bar low price.
    Low,
    /// Bar close price.
    Close,
    /// Bar traded volume.
    Volume,
    /// Generic single real series (binds to `close` on OHLCV inputs or arbitrary upstream series).
    Real,
    /// Second arbitrary real series (e.g. `add`, `beta`, `correl`, `crossover`).
    Real2,
    /// Per-bar dynamic period series (e.g. `mavp`).
    Periods,
}

impl InputSlot {
    /// Canonical lowercase name of this input slot.
    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::High => "high",
            Self::Low => "low",
            Self::Close => "close",
            Self::Volume => "volume",
            Self::Real => "real",
            Self::Real2 => "real2",
            Self::Periods => "periods",
        }
    }

    /// Returns `true` if this slot can be satisfied directly by an [`OhlcvView`] / [`BarSample`].
    #[inline]
    pub const fn is_ohlcv_bindable(self) -> bool {
        matches!(
            self,
            Self::Open | Self::High | Self::Low | Self::Close | Self::Volume | Self::Real
        )
    }
}

/// Parameter validation and UI editor hint.
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(tag = "kind", rename_all = "snake_case"))]
pub enum ParamKind {
    /// Integer parameter such as lookback period or smoothing window.
    Int {
        /// Inclusive lower bound.
        min: i64,
        /// Inclusive upper bound recommended for UI controls.
        max: i64,
    },
    /// Floating-point parameter such as standard deviation multiplier or acceleration factor.
    Float {
        /// Inclusive lower bound.
        min: Real,
        /// Inclusive upper bound recommended for UI controls.
        max: Real,
        /// Recommended UI step increment.
        step: Real,
    },
}

/// Typed specification for one indicator parameter.
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ParamSpec {
    /// Parameter name matching `IndicatorMetadata::option_names`.
    pub name: &'static str,
    /// Standard default value (guaranteed valid for the indicator).
    pub default: Real,
    /// Numeric type and recommended bounds.
    pub kind: ParamKind,
}

impl ParamSpec {
    /// Convenience constructor for an integer parameter specification.
    #[inline]
    pub const fn int(name: &'static str, default: i64, min: i64, max: i64) -> Self {
        Self {
            name,
            default: default as Real,
            kind: ParamKind::Int { min, max },
        }
    }

    /// Convenience constructor for a floating-point parameter specification.
    #[inline]
    pub const fn float(
        name: &'static str,
        default: Real,
        min: Real,
        max: Real,
        step: Real,
    ) -> Self {
        Self {
            name,
            default,
            kind: ParamKind::Float { min, max, step },
        }
    }
}

/// Chart rendering hint for one indicator output column.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub enum OutputPlotKind {
    /// Standard continuous line series.
    Line,
    /// Zero-baseline histogram bars (e.g. MACD histogram, AO).
    Histogram,
    /// Upper envelope / channel band (e.g. BOLL/ENE/KC/DC upper).
    BandUpper,
    /// Centerline of a channel / envelope (e.g. BOLL/ENE/KC middle).
    BandMid,
    /// Lower envelope / channel band (e.g. BOLL/ENE/KC/DC lower).
    BandLower,
    /// Discrete markers / dots (e.g. Parabolic SAR).
    Dots,
}

/// Typed specification for one indicator output series.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct OutputSpec {
    /// Output column name matching `IndicatorMetadata::output_names`.
    pub name: &'static str,
    /// Recommended chart rendering style.
    pub plot: OutputPlotKind,
}

/// Single OHLCV bar sample for zero-allocation realtime `commit_bar` / `preview_bar`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct BarSample {
    /// Open price.
    pub open: Real,
    /// High price.
    pub high: Real,
    /// Low price.
    pub low: Real,
    /// Close price.
    pub close: Real,
    /// Traded volume.
    pub volume: Real,
}

impl BarSample {
    /// Construct a full OHLCV bar sample.
    #[inline]
    pub const fn new(open: Real, high: Real, low: Real, close: Real, volume: Real) -> Self {
        Self {
            open,
            high,
            low,
            close,
            volume,
        }
    }

    /// Construct a close-only bar sample (for single-series indicators).
    #[inline]
    pub const fn from_close(close: Real) -> Self {
        Self {
            open: close,
            high: close,
            low: close,
            close,
            volume: 0.0,
        }
    }

    /// Extract the value corresponding to an [`InputSlot`].
    #[inline]
    pub const fn slot(&self, slot: InputSlot) -> Option<Real> {
        match slot {
            InputSlot::Open => Some(self.open),
            InputSlot::High => Some(self.high),
            InputSlot::Low => Some(self.low),
            InputSlot::Close | InputSlot::Real => Some(self.close),
            InputSlot::Volume => Some(self.volume),
            InputSlot::Real2 | InputSlot::Periods => None,
        }
    }
}

/// Zero-copy Structure-of-Arrays (SoA) OHLCV slice view for batch indicator evaluation.
#[derive(Debug, Clone, Copy)]
pub struct OhlcvView<'a> {
    /// Open price series.
    pub open: &'a [Real],
    /// High price series.
    pub high: &'a [Real],
    /// Low price series.
    pub low: &'a [Real],
    /// Close price series.
    pub close: &'a [Real],
    /// Volume series (may be empty if only price-based indicators are evaluated).
    pub volume: &'a [Real],
}

impl<'a> OhlcvView<'a> {
    /// Construct a view from full OHLCV slices.
    #[inline]
    pub const fn new(
        open: &'a [Real],
        high: &'a [Real],
        low: &'a [Real],
        close: &'a [Real],
        volume: &'a [Real],
    ) -> Self {
        Self {
            open,
            high,
            low,
            close,
            volume,
        }
    }

    /// Construct a view from a close-only slice (for single-series indicators).
    #[inline]
    pub const fn from_close(close: &'a [Real]) -> Self {
        Self {
            open: close,
            high: close,
            low: close,
            close,
            volume: &[],
        }
    }

    /// Construct a view from high/low/close slices (open aliases close, volume is empty).
    #[inline]
    pub const fn from_hlc(high: &'a [Real], low: &'a [Real], close: &'a [Real]) -> Self {
        Self {
            open: close,
            high,
            low,
            close,
            volume: &[],
        }
    }

    /// Construct a view from high/low/close/volume slices (open aliases close).
    #[inline]
    pub const fn from_hlcv(
        high: &'a [Real],
        low: &'a [Real],
        close: &'a [Real],
        volume: &'a [Real],
    ) -> Self {
        Self {
            open: close,
            high,
            low,
            close,
            volume,
        }
    }

    /// Return the row count of this view (length of `close`).
    #[inline]
    pub const fn len(&self) -> usize {
        self.close.len()
    }

    /// Return `true` when `close` is empty.
    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.close.is_empty()
    }

    /// Read the bar sample at `index`, returning `None` if out of bounds.
    #[inline]
    pub fn bar_at(&self, index: usize) -> Option<BarSample> {
        let close = *self.close.get(index)?;
        Some(BarSample {
            open: self.open.get(index).copied().unwrap_or(close),
            high: self.high.get(index).copied().unwrap_or(close),
            low: self.low.get(index).copied().unwrap_or(close),
            close,
            volume: self.volume.get(index).copied().unwrap_or(0.0),
        })
    }

    /// Stack-bind the required [`InputSlot`] slices for an indicator without heap allocation.
    pub fn bind_slots(
        &self,
        indicator: &'static str,
        slots: &[InputSlot],
        out: &mut [&'a [Real]; MAX_INDICATOR_INPUTS],
    ) -> Result<(usize, usize), IndicatorError> {
        let count = slots.len();
        if count > MAX_INDICATOR_INPUTS {
            return Err(IndicatorError::WrongInputCount {
                indicator,
                expected: MAX_INDICATOR_INPUTS,
                actual: count,
            });
        }
        let mut expected_len: Option<usize> = None;
        for (idx, &slot) in slots.iter().enumerate() {
            let slice: &'a [Real] = match slot {
                InputSlot::Open => self.open,
                InputSlot::High => self.high,
                InputSlot::Low => self.low,
                InputSlot::Close | InputSlot::Real => self.close,
                InputSlot::Volume => self.volume,
                InputSlot::Real2 | InputSlot::Periods => {
                    return Err(IndicatorError::UnsupportedInputSlot {
                        indicator,
                        slot: slot.as_str(),
                    });
                }
            };
            match expected_len {
                None => expected_len = Some(slice.len()),
                Some(exp) if slice.len() != exp => {
                    return Err(IndicatorError::InputLengthMismatch {
                        indicator,
                        expected: exp,
                        actual: slice.len(),
                        input_index: idx,
                    });
                }
                Some(_) => {}
            }
            out[idx] = slice;
        }
        Ok((count, expected_len.unwrap_or(0)))
    }
}

/// Owned Structure-of-Arrays (SoA) OHLCV buffer reusable across indicator batches.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OhlcvBuf {
    /// Open price buffer.
    pub open: Vec<Real>,
    /// High price buffer.
    pub high: Vec<Real>,
    /// Low price buffer.
    pub low: Vec<Real>,
    /// Close price buffer.
    pub close: Vec<Real>,
    /// Volume buffer.
    pub volume: Vec<Real>,
}

impl OhlcvBuf {
    /// Pre-allocate all five OHLCV vectors for `capacity` bars.
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            open: Vec::with_capacity(capacity),
            high: Vec::with_capacity(capacity),
            low: Vec::with_capacity(capacity),
            close: Vec::with_capacity(capacity),
            volume: Vec::with_capacity(capacity),
        }
    }

    /// Clear all vectors while retaining allocated capacity.
    pub fn clear(&mut self) {
        self.open.clear();
        self.high.clear();
        self.low.clear();
        self.close.clear();
        self.volume.clear();
    }

    /// Append one [`BarSample`].
    #[inline]
    pub fn push(&mut self, bar: BarSample) {
        self.open.push(bar.open);
        self.high.push(bar.high);
        self.low.push(bar.low);
        self.close.push(bar.close);
        self.volume.push(bar.volume);
    }

    /// Return the number of bars stored.
    #[inline]
    pub fn len(&self) -> usize {
        self.close.len()
    }

    /// Return `true` when no bars are stored.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.close.is_empty()
    }

    /// Borrow a zero-copy [`OhlcvView`].
    #[inline]
    pub fn as_view(&self) -> OhlcvView<'_> {
        OhlcvView {
            open: &self.open,
            high: &self.high,
            low: &self.low,
            close: &self.close,
            volume: &self.volume,
        }
    }
}
