//! Rust technical-indicator core for `alpha2` and `tradeblazer`.
//!
//! The public API is organized into three orthogonal layers:
//!
//! - **Batch & Catalog** ([`batch`], [`catalog`]): zero-intermediate-allocation, NaN-aligned
//!   evaluation on typed [`OhlcvView`] / [`OhlcvBuf`], native indicator-on-indicator nesting
//!   ([`eval_series`], [`eval_nested_ohlcv`]), reusable [`IndicatorWorkspace`], and typed
//!   metadata ([`InputSlot`], [`ParamSpec`], [`OutputSpec`], [`IndicatorDescriptor`]).
//! - **Realtime & Preview** ([`realtime`]): `Send + Clone` [`RealtimeEngine`] and
//!   [`ChainedRealtime`] covering 100% of built-in indicators with zero-allocation
//!   `commit_bar`, zero-drift forming-bar `preview_bar`, and single-pass `seed_ohlcv`.
//! - **Low-level Trait & Stream** ([`Indicator`], [`IndicatorStream`], [`IndicatorState`]):
//!   short-output kernels (`run`, `run_single`, `run_in_place`) and incremental state.
//! - **Shared Low-Level Kernels** ([`kernels`]): zero-allocation `Send + Clone`
//!   primitives (`EmaKernel`, `CnSmaKernel`, `WildersKernel`, `RollingMinMaxKernel`,
//!   `RollingStdDevKernel`, `EwmaVolKernel`) reused by `alpha2` CTA/live rules and `tradeblazer`.
//! - **Candlestick Patterns** ([`candles`]): 26 classical candlestick pattern detectors
//!   including [`run_candles_ohlcv`].
//!
//! # Batch OHLCV example
//!
//! ```
//! use tulipindicators::{eval_ohlcv, OhlcvView, Real};
//!
//! let closes: Vec<Real> = vec![100.0, 101.0, 102.0, 101.5, 103.0];
//! let frame = eval_ohlcv("sma", &OhlcvView::from_close(&closes), &[3.0])?;
//! let sma = frame.primary().expect("sma output column");
//!
//! assert_eq!(frame.lookback, 2);
//! assert!(sma.get(0).is_none());
//! assert!(sma.get(1).is_none());
//! assert_eq!(sma.get(2), Some(101.0));
//! # Ok::<(), tulipindicators::IndicatorError>(())
//! ```
//!
//! # Indicator nesting example (`SMA(RSI(3), 2)`)
//!
//! ```
//! use tulipindicators::{eval_nested_ohlcv, OhlcvView, Real};
//!
//! let closes: Vec<Real> = vec![100.0, 101.0, 102.0, 101.5, 103.0, 104.0, 105.0];
//! let nested = eval_nested_ohlcv("sma", &[2.0], "rsi", &[3.0], 0, &OhlcvView::from_close(&closes))?;
//!
//! assert!(!nested.is_overlay);
//! assert_eq!(nested.input_len, closes.len());
//! assert!(nested.primary().unwrap().get(closes.len() - 1).is_some());
//! # Ok::<(), tulipindicators::IndicatorError>(())
//! ```
//!
//! # Low-level batch example
//!
//! ```
//! use tulipindicators::{Indicator, Real, Rsi};
//!
//! let closes: Vec<Real> = vec![100.0, 101.0, 102.0, 101.5, 103.0];
//! let values = Rsi.run_single(&[&closes], &[3.0])?;
//! assert!(!values.is_empty());
//! # Ok::<(), tulipindicators::IndicatorError>(())
//! ```

pub mod batch;
pub mod benchmark;
pub mod candles;
pub mod catalog;
pub mod core;
pub mod indicators;
pub mod kernels;
pub mod realtime;
pub mod registry;
pub mod state;

pub use crate::batch::{
    eval_into, eval_nested_ohlcv, eval_ohlcv, eval_ohlcv_indicator, eval_ohlcv_into, eval_series,
    eval_series_indicator, eval_series_into, AlignedColumn, AlignedFrame, IndicatorWorkspace,
    WorkspaceView,
};
pub use crate::candles::{
    all_candles, candle_count, find_candle, get_candle_info, run_candle_named, run_candle_pattern,
    run_candles, run_candles_ohlcv, CandleConfig, CandleHit, CandleInfo, CandleResult, CandleSet,
    TC_ABANDONED_BABY_BEAR, TC_ABANDONED_BABY_BULL, TC_ALL, TC_BIG_BLACK_CANDLE,
    TC_BIG_WHITE_CANDLE, TC_BLACK_MARUBOZU, TC_DOJI, TC_DRAGONFLY_DOJI, TC_ENGULFING_BEAR,
    TC_ENGULFING_BULL, TC_EVENING_DOJI_STAR, TC_EVENING_STAR, TC_FOUR_PRICE_DOJI,
    TC_GRAVESTONE_DOJI, TC_HAMMER, TC_HANGING_MAN, TC_INVERTED_HAMMER, TC_LONG_LEGGED_DOJI,
    TC_MARUBOZU, TC_MORNING_DOJI_STAR, TC_MORNING_STAR, TC_NONE, TC_SHOOTING_STAR, TC_SPINNING_TOP,
    TC_STAR, TC_THREE_BLACK_CROWS, TC_THREE_WHITE_SOLDIERS, TC_WHITE_MARUBOZU,
};
pub use crate::catalog::{all_descriptors, describe, IndicatorDescriptor};
pub use crate::core::error::IndicatorError;
pub use crate::core::indicator::{Indicator, IndicatorMetadata, IndicatorStream};
pub use crate::core::types::{
    BarSample, IndicatorCategory, InputSlot, OhlcvBuf, OhlcvView, OutputPlotKind, OutputSpec,
    ParamKind, ParamSpec, Real, MAX_INDICATOR_INPUTS, MAX_INDICATOR_OUTPUTS,
};
pub use crate::indicators::indicator::{
    Adx, AdxState, Adxr, AdxrState, Atr, AtrState, Bias, Di, DiState, Dm, DmState, Dx, DxState,
    Kdj, Macd, MacdState, Natr, NatrState, Ppo, PpoState, Rsi, RsiState, Stoch, StochState,
};
pub use crate::indicators::overlay::{
    Bbi, Ema, EmaState, Ene, Sma, SmaState, Tower, Wilders, WildersState,
};
pub use crate::kernels::{
    slice_stddev, CnSmaKernel, EmaKernel, EwmaVolKernel, RollingMinMaxKernel, RollingStdDevKernel,
    WildersKernel,
};
pub use crate::realtime::{ChainedRealtime, RealtimeEngine};
pub use crate::registry::{
    all, find, ATR, BBANDS, BBI, BIAS, DEMA, EMA, ENE, KDJ, MACD, RSI, SMA, STOCH, TEMA, TOWER,
    TRIX,
};
pub use crate::state::IndicatorState;
