//! Optional ndarray adapter for row-aligned indicator frames.
//!
//! The core crate remains slice-first because all generated indicator kernels already
//! operate on slices. This module accepts `ArrayView1<Real>` at the boundary and only
//! copies when an ndarray view is not contiguous.

use crate::core::error::IndicatorError;
use crate::core::indicator::Indicator;
use crate::core::types::Real;
use crate::frame::{run_aligned, run_aligned_by_name, IndicatorFrame};
use ndarray::ArrayView1;
use std::borrow::Cow;

/// Run an indicator over ndarray input views and return row-aligned outputs.
pub fn run_aligned_ndarray<'a, I: Indicator + ?Sized>(
    indicator: &I,
    inputs: &[ArrayView1<'a, Real>],
    options: &[Real],
) -> Result<IndicatorFrame, IndicatorError> {
    let storage: Vec<Cow<'a, [Real]>> = inputs
        .iter()
        .map(|input| contiguous_or_owned(*input))
        .collect();
    let slices: Vec<&[Real]> = storage.iter().map(Cow::as_ref).collect();
    run_aligned(indicator, &slices, options)
}

/// Run a registry-selected indicator over ndarray input views.
pub fn run_aligned_ndarray_by_name<'a>(
    name: &str,
    inputs: &[ArrayView1<'a, Real>],
    options: &[Real],
) -> Result<IndicatorFrame, IndicatorError> {
    let storage: Vec<Cow<'a, [Real]>> = inputs
        .iter()
        .map(|input| contiguous_or_owned(*input))
        .collect();
    let slices: Vec<&[Real]> = storage.iter().map(Cow::as_ref).collect();
    run_aligned_by_name(name, &slices, options)
}

/// Borrow contiguous ndarray storage and copy only strided or otherwise non-contiguous views.
fn contiguous_or_owned<'a>(input: ArrayView1<'a, Real>) -> Cow<'a, [Real]> {
    match input.to_slice() {
        Some(slice) => Cow::Borrowed(slice),
        None => Cow::Owned(input.iter().copied().collect()),
    }
}
