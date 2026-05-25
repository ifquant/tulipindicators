use ndarray::array;
use tulipindicators::{
    run_aligned, run_aligned_ndarray, run_aligned_ndarray_by_name, IndicatorError, Real, SMA,
};

#[test]
fn ndarray_contiguous_view_matches_slice_runner() -> Result<(), IndicatorError> {
    let closes = array![1.0, 2.0, 3.0, 4.0, 5.0];
    let slice_values: Vec<Real> = closes.iter().copied().collect();
    let expected = run_aligned(&SMA, &[&slice_values], &[3.0])?;
    let actual = run_aligned_ndarray(&SMA, &[closes.view()], &[3.0])?;

    assert_eq!(actual, expected);
    Ok(())
}

#[test]
fn ndarray_strided_view_copies_before_running() -> Result<(), IndicatorError> {
    let matrix = array![
        [100.0, 1.0],
        [101.0, 2.0],
        [102.0, 3.0],
        [103.0, 4.0],
        [104.0, 5.0],
    ];
    let closes = matrix.column(1);
    let expected_values: Vec<Real> = closes.iter().copied().collect();
    let expected = run_aligned(&SMA, &[&expected_values], &[3.0])?;
    let actual = run_aligned_ndarray_by_name("sma", &[closes], &[3.0])?;

    assert_eq!(actual, expected);
    Ok(())
}
