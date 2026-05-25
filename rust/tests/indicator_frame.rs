use tulipindicators::{
    run_aligned, run_aligned_by_name, Indicator, IndicatorError, Real, BBANDS, SMA,
};

#[test]
fn aligns_single_output_to_input_rows() -> Result<(), IndicatorError> {
    let closes: Vec<Real> = vec![1.0, 2.0, 3.0, 4.0, 5.0];
    let frame = run_aligned(&SMA, &[&closes], &[3.0])?;
    let sma = frame.column("sma").expect("sma output column");

    assert_eq!(frame.indicator, "sma");
    assert_eq!(frame.input_len, closes.len());
    assert_eq!(frame.lookback, 2);
    assert_eq!(sma.values, vec![0.0, 0.0, 2.0, 3.0, 4.0]);
    assert_eq!(sma.valid, vec![false, false, true, true, true]);
    assert_eq!(SMA.run_single(&[&closes], &[3.0])?, vec![2.0, 3.0, 4.0]);

    Ok(())
}

#[test]
fn aligns_multi_output_indicator_columns() -> Result<(), IndicatorError> {
    let closes: Vec<Real> = vec![10.0, 11.0, 12.0, 13.0, 14.0];
    let frame = run_aligned(&BBANDS, &[&closes], &[3.0, 2.0])?;

    assert_eq!(frame.indicator, "bbands");
    assert_eq!(frame.columns.len(), 3);
    assert_eq!(frame.lookback, 2);

    for name in ["bbands_lower", "bbands_middle", "bbands_upper"] {
        let column = frame.column(name).expect("bbands output column");
        assert_eq!(column.values.len(), closes.len());
        assert_eq!(column.valid, vec![false, false, true, true, true]);
    }

    Ok(())
}

#[test]
fn validates_input_count_and_lengths_before_alignment() {
    let closes: Vec<Real> = vec![1.0, 2.0, 3.0];
    let highs: Vec<Real> = vec![1.5, 2.5];

    let missing = run_aligned(&SMA, &[], &[3.0]).expect_err("missing input should fail");
    assert!(matches!(
        missing,
        IndicatorError::WrongInputCount {
            indicator: "sma",
            expected: 1,
            actual: 0,
        }
    ));

    let mismatched =
        run_aligned_by_name("beta", &[&closes, &highs], &[2.0]).expect_err("length mismatch");
    assert!(matches!(
        mismatched,
        IndicatorError::InputLengthMismatch {
            indicator: "beta",
            expected: 3,
            actual: 2,
            input_index: 1,
        }
    ));
}
