//! Overlay and moving-average family.
//!
//! These indicators are meant to be plotted on or alongside price rather than
//! treated as standalone oscillators. The module collects moving averages,
//! price overlays, bands, and related smoothers under one family boundary.

mod bbands;
mod bbi;
mod beta_channels;
mod beta_smoothers;
mod dema;
mod ema;
mod ene;
mod hma;
mod kama;
mod prices;
mod sma;
mod t3;
pub(crate) mod talib_ma;
mod tema;
mod tower;
mod trima;
mod vidya;
mod vwma;
mod wilders;
mod wma;
mod zlema;

pub use bbands::Bbands;
pub use bbi::Bbi;
pub use beta_channels::{Abands, Ce, Dc, Kc, Pbands, Pc, Vwap};
pub use beta_smoothers::{Alma, Ikhts, Mama, Rmta};
pub use dema::Dema;
pub use ema::{Ema, EmaState};
pub use ene::Ene;
pub use hma::Hma;
pub use kama::Kama;
pub use prices::{AvgPrice, MedPrice, MidPrice, TypPrice, WcPrice};
pub use sma::{Sma, SmaState};
pub use t3::T3;
pub use talib_ma::{Ma, Mavp};
pub use tema::Tema;
pub use tower::Tower;
pub use trima::Trima;
pub use vidya::Vidya;
pub use vwma::Vwma;
pub use wilders::{Wilders, WildersState};
pub use wma::Wma;
pub use zlema::Zlema;
