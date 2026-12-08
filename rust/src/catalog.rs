//! Rich indicator metadata catalog: typed input slots, parameter specs, defaults, and chart plot hints.
//!
//! This module eliminates duplicate hardcoded parameter tables and string-matching boilerplate
//! in consumers such as `alpha2` and test harnesses.

use crate::core::indicator::{Indicator, IndicatorMetadata};
use crate::core::types::{
    IndicatorCategory, InputSlot, OutputPlotKind, OutputSpec, ParamSpec, Real, MAX_INDICATOR_INPUTS,
};
use crate::registry;

/// Serializable, UI-ready descriptor for one registered indicator.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct IndicatorDescriptor {
    /// Short lowercase registry name (e.g. `"ema"`, `"kdj"`, `"bbands"`).
    pub name: &'static str,
    /// Human-readable full name.
    pub full_name: &'static str,
    /// Coarse category.
    pub category: IndicatorCategory,
    /// Whether this indicator renders on the primary price axis by default.
    pub is_overlay: bool,
    /// Whether this indicator can be bound automatically to an [`crate::OhlcvView`].
    pub supports_ohlcv: bool,
    /// Whether this indicator accepts a single numeric series (eligible for indicator-on-indicator nesting).
    pub supports_nesting: bool,
    /// Typed input slots in call order.
    pub inputs: Vec<InputSlot>,
    /// Typed parameter specifications including valid defaults and UI bounds.
    pub params: Vec<ParamSpec>,
    /// Typed output column specifications including chart plot hints.
    pub outputs: Vec<OutputSpec>,
}

/// Resolve typed [`InputSlot`]s from an [`IndicatorMetadata`]'s `input_names`.
///
/// Returns `(slots_array, count)` without heap allocation.
pub fn input_slots_for(metadata: &IndicatorMetadata) -> ([InputSlot; MAX_INDICATOR_INPUTS], usize) {
    let mut slots = [InputSlot::Real; MAX_INDICATOR_INPUTS];
    let mut real_seen = false;
    let count = metadata.input_names.len().min(MAX_INDICATOR_INPUTS);
    for (idx, &raw) in metadata.input_names.iter().take(count).enumerate() {
        slots[idx] = match raw {
            "open" => InputSlot::Open,
            "high" => InputSlot::High,
            "low" => InputSlot::Low,
            "close" => InputSlot::Close,
            "volume" => InputSlot::Volume,
            "periods" => InputSlot::Periods,
            "real" => {
                if real_seen {
                    InputSlot::Real2
                } else {
                    real_seen = true;
                    InputSlot::Real
                }
            }
            _ => InputSlot::Real2,
        };
    }
    (slots, count)
}

/// Classify the chart rendering style for one output column.
pub fn output_plot_kind(indicator_name: &str, output_name: &str) -> OutputPlotKind {
    match (indicator_name, output_name) {
        ("psar" | "sarext", _) => OutputPlotKind::Dots,
        (_, "macd_histogram" | "ao" | "adosc" | "bop" | "cmf" | "vosc") => {
            OutputPlotKind::Histogram
        }
        (
            _,
            "bbands_upper" | "ene_upper" | "kc_upper" | "dc_upper" | "pbands_upper" | "upper_band"
            | "pc_high" | "ce_high",
        ) => OutputPlotKind::BandUpper,
        (_, "bbands_middle" | "ene_middle" | "kc_middle" | "middle_point") => {
            OutputPlotKind::BandMid
        }
        (
            _,
            "bbands_lower" | "ene_lower" | "kc_lower" | "dc_lower" | "pbands_lower" | "lower_band"
            | "pc_low" | "ce_low",
        ) => OutputPlotKind::BandLower,
        _ => OutputPlotKind::Line,
    }
}

/// Return typed [`OutputSpec`]s for every output column of `metadata`.
pub fn output_specs_for(metadata: &IndicatorMetadata) -> Vec<OutputSpec> {
    metadata
        .output_names
        .iter()
        .map(|&out| OutputSpec {
            name: out,
            plot: output_plot_kind(metadata.name, out),
        })
        .collect()
}

// Reusable static single-parameter spec slices.
static P_NONE: &[ParamSpec] = &[];
static P_PERIOD_14_MIN1: &[ParamSpec] = &[ParamSpec::int("period", 14, 1, 500)];
static P_PERIOD_14_MIN2: &[ParamSpec] = &[ParamSpec::int("period", 14, 2, 500)];
static P_PERIOD_20_MIN1: &[ParamSpec] = &[ParamSpec::int("period", 20, 1, 500)];
static P_PERIOD_20_MIN2: &[ParamSpec] = &[ParamSpec::int("period", 20, 2, 500)];
static P_PERIOD_10_MIN1: &[ParamSpec] = &[ParamSpec::int("period", 10, 1, 500)];
static P_PERIOD_10_MIN2: &[ParamSpec] = &[ParamSpec::int("period", 10, 2, 500)];
static P_PERIOD_6_MIN1: &[ParamSpec] = &[ParamSpec::int("period", 6, 1, 500)];
static P_PERIOD_5_MIN1: &[ParamSpec] = &[ParamSpec::int("period", 5, 1, 500)];
static P_PERIOD_9_MIN1: &[ParamSpec] = &[ParamSpec::int("period", 9, 1, 500)];
static P_SIGNAL_9: &[ParamSpec] = &[ParamSpec::int("signal_period", 9, 1, 200)];
static P_REVERSAL_3: &[ParamSpec] = &[ParamSpec::int("reversal_bars", 3, 1, 50)];

// Multi-parameter static spec slices.
static P_ADOSC: &[ParamSpec] = &[
    ParamSpec::int("short_period", 3, 1, 200),
    ParamSpec::int("long_period", 10, 2, 500),
];
static P_ALMA: &[ParamSpec] = &[
    ParamSpec::int("period", 9, 1, 500),
    ParamSpec::float("offset", 0.85, 0.0, 1.0, 0.05),
    ParamSpec::float("sigma", 6.0, 0.1, 20.0, 0.5),
];
static P_APO_PPO: &[ParamSpec] = &[
    ParamSpec::int("short_period", 12, 1, 200),
    ParamSpec::int("long_period", 26, 2, 500),
];
static P_BBANDS: &[ParamSpec] = &[
    ParamSpec::int("period", 20, 2, 500),
    ParamSpec::float("stddev", 2.0, 0.1, 10.0, 0.1),
];
static P_BBI: &[ParamSpec] = &[
    ParamSpec::int("period1", 3, 1, 200),
    ParamSpec::int("period2", 6, 1, 200),
    ParamSpec::int("period3", 12, 1, 300),
    ParamSpec::int("period4", 24, 1, 500),
];
static P_CE: &[ParamSpec] = &[
    ParamSpec::int("period", 22, 1, 500),
    ParamSpec::float("coef", 3.0, 0.1, 10.0, 0.1),
];
static P_COPP: &[ParamSpec] = &[
    ParamSpec::int("short_roc_period", 11, 1, 200),
    ParamSpec::int("long_roc_period", 14, 1, 200),
    ParamSpec::int("wma_period", 10, 1, 200),
];
static P_ENE: &[ParamSpec] = &[
    ParamSpec::int("period", 10, 1, 500),
    ParamSpec::float("upper_pct", 11.0, 0.1, 100.0, 0.5),
    ParamSpec::float("lower_pct", 9.0, 0.1, 99.0, 0.5),
];
static P_KC: &[ParamSpec] = &[
    ParamSpec::int("period", 20, 1, 500),
    ParamSpec::float("multiple", 2.0, 0.1, 10.0, 0.1),
];
static P_KDJ: &[ParamSpec] = &[
    ParamSpec::int("period", 9, 1, 200),
    ParamSpec::int("k_smooth", 3, 1, 100),
    ParamSpec::int("d_smooth", 3, 1, 100),
];
static P_KST: &[ParamSpec] = &[
    ParamSpec::int("roc1_period", 10, 1, 200),
    ParamSpec::int("roc2_period", 15, 1, 200),
    ParamSpec::int("roc3_period", 20, 1, 200),
    ParamSpec::int("roc4_period", 30, 1, 200),
    ParamSpec::int("ma1_period", 10, 1, 200),
    ParamSpec::int("ma2_period", 10, 1, 200),
    ParamSpec::int("ma3_period", 10, 1, 200),
    ParamSpec::int("ma4_period", 15, 1, 200),
];
static P_KVO: &[ParamSpec] = &[
    ParamSpec::int("short_period", 34, 1, 200),
    ParamSpec::int("long_period", 55, 2, 500),
];
static P_MA: &[ParamSpec] = &[
    ParamSpec::int("period", 14, 1, 500),
    ParamSpec::int("ma_type", 0, 0, 8),
];
static P_MACD: &[ParamSpec] = &[
    ParamSpec::int("short_period", 12, 1, 200),
    ParamSpec::int("long_period", 26, 2, 500),
    ParamSpec::int("signal_period", 9, 1, 200),
];
static P_MACDEXT: &[ParamSpec] = &[
    ParamSpec::int("fast_period", 12, 1, 200),
    ParamSpec::int("fast_ma_type", 1, 0, 8),
    ParamSpec::int("slow_period", 26, 2, 500),
    ParamSpec::int("slow_ma_type", 1, 0, 8),
    ParamSpec::int("signal_period", 9, 1, 200),
    ParamSpec::int("signal_ma_type", 1, 0, 8),
];
static P_MAMA: &[ParamSpec] = &[
    ParamSpec::float("fastlimit", 0.5, 0.01, 0.99, 0.05),
    ParamSpec::float("slowlimit", 0.05, 0.01, 0.99, 0.01),
];
static P_MAVP: &[ParamSpec] = &[
    ParamSpec::int("min_period", 2, 2, 200),
    ParamSpec::int("max_period", 30, 2, 500),
    ParamSpec::int("ma_type", 0, 0, 8),
];
static P_PFE: &[ParamSpec] = &[
    ParamSpec::int("period", 10, 1, 200),
    ParamSpec::int("ema_period", 5, 1, 200),
];
static P_POSC: &[ParamSpec] = &[
    ParamSpec::int("period", 14, 1, 200),
    ParamSpec::int("ema_period", 3, 1, 200),
];
static P_PSAR: &[ParamSpec] = &[
    ParamSpec::float("acceleration_factor_step", 0.02, 0.001, 0.5, 0.01),
    ParamSpec::float("acceleration_factor_maximum", 0.2, 0.01, 1.0, 0.02),
];
static P_RMI: &[ParamSpec] = &[
    ParamSpec::int("period", 14, 1, 200),
    ParamSpec::int("lookback_period", 5, 1, 200),
];
static P_RMTA: &[ParamSpec] = &[
    ParamSpec::int("period", 14, 1, 500),
    ParamSpec::float("beta", 0.5, 0.0, 1.0, 0.05),
];
static P_RVI: &[ParamSpec] = &[
    ParamSpec::int("sma_period", 10, 1, 200),
    ParamSpec::int("stddev_period", 10, 1, 200),
];
static P_SAREXT: &[ParamSpec] = &[
    ParamSpec::float("start_value", 0.0, -100000.0, 100000.0, 1.0),
    ParamSpec::float("offset_on_reverse", 0.0, 0.0, 1.0, 0.01),
    ParamSpec::float("acceleration_init_long", 0.02, 0.0, 1.0, 0.01),
    ParamSpec::float("acceleration_long", 0.02, 0.0, 1.0, 0.01),
    ParamSpec::float("acceleration_max_long", 0.2, 0.0, 1.0, 0.02),
    ParamSpec::float("acceleration_init_short", 0.02, 0.0, 1.0, 0.01),
    ParamSpec::float("acceleration_short", 0.02, 0.0, 1.0, 0.01),
    ParamSpec::float("acceleration_max_short", 0.2, 0.0, 1.0, 0.02),
];
static P_SMI: &[ParamSpec] = &[
    ParamSpec::int("q_period", 10, 1, 200),
    ParamSpec::int("r_period", 3, 1, 200),
    ParamSpec::int("s_period", 3, 1, 200),
];
static P_STOCH: &[ParamSpec] = &[
    ParamSpec::int("k_period", 9, 1, 200),
    ParamSpec::int("k_slowing_period", 3, 1, 100),
    ParamSpec::int("d_period", 3, 1, 100),
];
static P_T3: &[ParamSpec] = &[
    ParamSpec::int("period", 5, 2, 200),
    ParamSpec::float("vfactor", 0.7, 0.0, 1.0, 0.05),
];
static P_TSI: &[ParamSpec] = &[
    ParamSpec::int("y_period", 25, 1, 200),
    ParamSpec::int("z_period", 13, 1, 200),
];
static P_ULTOSC: &[ParamSpec] = &[
    ParamSpec::int("short_period", 7, 1, 200),
    ParamSpec::int("medium_period", 14, 1, 200),
    ParamSpec::int("long_period", 28, 1, 500),
];
static P_VIDYA: &[ParamSpec] = &[
    ParamSpec::int("short_period", 5, 1, 200),
    ParamSpec::int("long_period", 20, 2, 500),
    ParamSpec::float("alpha", 0.2, 0.01, 1.0, 0.05),
];
static P_VOSC: &[ParamSpec] = &[
    ParamSpec::int("short_period", 5, 1, 200),
    ParamSpec::int("long_period", 10, 2, 500),
];

/// Return the typed parameter specifications (including valid defaults) for any built-in indicator.
pub fn param_specs_for(metadata: &IndicatorMetadata) -> &'static [ParamSpec] {
    if metadata.option_names.is_empty() {
        return P_NONE;
    }
    match metadata.name {
        // Multi-option indicators
        "adosc" => P_ADOSC,
        "alma" => P_ALMA,
        "apo" | "ppo" => P_APO_PPO,
        "bbands" => P_BBANDS,
        "bbi" => P_BBI,
        "ce" => P_CE,
        "copp" => P_COPP,
        "ene" => P_ENE,
        "kc" => P_KC,
        "kdj" => P_KDJ,
        "kst" => P_KST,
        "kvo" => P_KVO,
        "ma" => P_MA,
        "macd" => P_MACD,
        "macdext" => P_MACDEXT,
        "mama" => P_MAMA,
        "mavp" => P_MAVP,
        "pfe" => P_PFE,
        "posc" => P_POSC,
        "psar" => P_PSAR,
        "rmi" => P_RMI,
        "rmta" => P_RMTA,
        "rvi" => P_RVI,
        "sarext" => P_SAREXT,
        "smi" => P_SMI,
        "stoch" => P_STOCH,
        "t3" => P_T3,
        "tsi" => P_TSI,
        "ultosc" => P_ULTOSC,
        "vidya" => P_VIDYA,
        "vosc" => P_VOSC,
        // Single-option indicators with specialized names/defaults
        "macdfix" => P_SIGNAL_9,
        "tower" => P_REVERSAL_3,
        "bias" => P_PERIOD_6_MIN1,
        "ikhts" | "fisher" => P_PERIOD_9_MIN1,
        "lag" | "decay" | "edecay" => P_PERIOD_5_MIN1,
        "sma" | "ema" | "dema" | "tema" | "wma" | "hma" | "trima" | "zlema" | "vwap" | "vwma"
        | "dc" | "abands" | "pbands" | "pc" | "cmf" | "stddev" | "var" | "md" => P_PERIOD_20_MIN1,
        "dpo" | "mass" | "beta" | "correl" => P_PERIOD_20_MIN2,
        "adx" | "adxr" | "imi" | "cvi" | "stderr" => P_PERIOD_14_MIN2,
        "mom" | "roc" | "rocr" | "rocr100" | "volatility" => P_PERIOD_10_MIN1,
        "stochrsi" => P_PERIOD_10_MIN2,
        _ => P_PERIOD_14_MIN1,
    }
}

/// Build default parameter values for an indicator.
pub fn default_options_for(metadata: &IndicatorMetadata) -> Vec<Real> {
    param_specs_for(metadata)
        .iter()
        .map(|spec| spec.default)
        .collect()
}

/// Build an [`IndicatorDescriptor`] for one indicator.
pub fn describe(indicator: &dyn Indicator) -> IndicatorDescriptor {
    let meta = indicator.metadata();
    let (slots, count) = input_slots_for(meta);
    let inputs = slots[..count].to_vec();
    let supports_ohlcv = inputs.iter().all(|s| s.is_ohlcv_bindable());
    let supports_nesting = count == 1 && matches!(inputs[0], InputSlot::Real | InputSlot::Close);
    IndicatorDescriptor {
        name: meta.name,
        full_name: meta.full_name,
        category: meta.category,
        is_overlay: matches!(meta.category, IndicatorCategory::Overlay),
        supports_ohlcv,
        supports_nesting,
        inputs,
        params: param_specs_for(meta).to_vec(),
        outputs: output_specs_for(meta),
    }
}

/// Return full descriptors for all 153 built-in indicators in registry order.
pub fn all_descriptors() -> Vec<IndicatorDescriptor> {
    registry::all().iter().map(|&ind| describe(ind)).collect()
}
