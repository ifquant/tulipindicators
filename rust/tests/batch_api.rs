use tulipindicators::{
    all, all_descriptors, eval_nested_ohlcv, eval_ohlcv, eval_ohlcv_indicator, eval_series,
    BarSample, Indicator, IndicatorError, IndicatorWorkspace, OhlcvBuf, OutputPlotKind, Real,
    BBANDS, EMA, KDJ, MACD, RSI, SMA,
};

fn sample_ohlcv(n: usize) -> OhlcvBuf {
    let mut buf = OhlcvBuf::with_capacity(n);
    let mut prev: Real = 3500.0;
    for i in 0..n {
        let wave = ((i as Real) * 0.21).sin() * 42.0 + ((i as Real) * 0.07).cos() * 18.0;
        let close = 3500.0 + wave;
        let open = prev;
        let high = open.max(close) + 6.5 + (i % 5) as Real;
        let low = open.min(close) - 6.5 - (i % 4) as Real;
        let volume = 500.0 + ((i % 9) as Real) * 120.0;
        buf.push(BarSample::new(open, high, low, close, volume));
        prev = close;
    }
    buf
}

#[test]
fn all_153_indicators_have_exact_catalog_specs_and_valid_defaults() {
    let descriptors = all_descriptors();
    assert_eq!(descriptors.len(), all().len());

    let buf = sample_ohlcv(160);
    let view = buf.as_view();

    for (ind, desc) in all().iter().zip(descriptors.iter()) {
        let meta = ind.metadata();
        assert_eq!(desc.name, meta.name);
        assert_eq!(
            desc.params.len(),
            meta.option_names.len(),
            "{}: param_specs count mismatch",
            meta.name
        );
        for (spec, &expected_name) in desc.params.iter().zip(meta.option_names.iter()) {
            assert_eq!(
                spec.name, expected_name,
                "{}: param spec name mismatch",
                meta.name
            );
        }
        assert_eq!(desc.outputs.len(), meta.output_names.len());
        assert_eq!(desc.inputs.len(), meta.input_names.len());

        let defaults = meta.default_options();
        let lb = ind
            .lookback(&defaults)
            .unwrap_or_else(|e| panic!("{}: default_options rejected by lookback: {e}", meta.name));
        assert!(
            lb < buf.len(),
            "{}: default lookback {} >= sample len {}",
            meta.name,
            lb,
            buf.len()
        );

        if desc.supports_ohlcv {
            let frame = eval_ohlcv_indicator(*ind, &view, &defaults)
                .unwrap_or_else(|e| panic!("{}: eval_ohlcv failed with defaults: {e}", meta.name));
            assert_eq!(frame.input_len, buf.len());
            assert_eq!(frame.lookback, lb);
            assert_eq!(frame.columns.len(), meta.output_names.len());
            for col in &frame.columns {
                assert_eq!(col.len(), buf.len());
                for i in 0..lb {
                    assert!(
                        col.values[i].is_nan(),
                        "{}: expected NaN at warmup idx {i}",
                        meta.name
                    );
                }
            }
        }
    }
}

#[test]
fn eval_ohlcv_matches_low_level_run_and_exposes_plot_kinds() -> Result<(), IndicatorError> {
    let buf = sample_ohlcv(120);
    let view = buf.as_view();

    let bb = eval_ohlcv("bbands", &view, &[20.0, 2.0])?;
    assert!(bb.is_overlay);
    assert_eq!(bb.lookback, 19);
    assert_eq!(bb.columns[0].plot, OutputPlotKind::BandLower);
    assert_eq!(bb.columns[1].plot, OutputPlotKind::BandMid);
    assert_eq!(bb.columns[2].plot, OutputPlotKind::BandUpper);

    let raw = BBANDS.run(&[view.close], &[20.0, 2.0])?;
    for (c, expected) in raw.iter().enumerate() {
        assert_eq!(&bb.columns[c].values[19..], expected.as_slice());
    }

    let macd = eval_ohlcv("macd", &view, &[12.0, 26.0, 9.0])?;
    assert!(!macd.is_overlay);
    assert_eq!(
        macd.column("macd_histogram").unwrap().plot,
        OutputPlotKind::Histogram
    );

    let kdj = eval_ohlcv("kdj", &view, &[9.0, 3.0, 3.0])?;
    assert!(!kdj.is_overlay);
    assert_eq!(kdj.lookback, 8);
    assert_eq!(kdj.columns[0].to_options()[7], None);
    assert!(kdj.columns[0].to_options()[8].is_some());
    Ok(())
}

#[test]
fn eval_series_and_nested_ohlcv_handle_leading_nan_warmup_and_inherit_overlay(
) -> Result<(), IndicatorError> {
    let buf = sample_ohlcv(100);
    let view = buf.as_view();

    // SMA(5) nested on RSI(14): oscillator scale must keep is_overlay == false
    let rsi = eval_ohlcv_indicator(&RSI, &view, &[14.0])?;
    let sma_of_rsi = eval_series("sma", rsi.primary_slice(), &[5.0])?;
    let via_helper = eval_nested_ohlcv("sma", &[5.0], "rsi", &[14.0], 0, &view)?;

    assert!(!via_helper.is_overlay);
    assert_eq!(sma_of_rsi.lookback, 14 + 4);
    assert_eq!(via_helper.lookback, 14 + 4);
    for i in 0..buf.len() {
        assert_eq!(
            sma_of_rsi.primary().unwrap().get(i),
            via_helper.primary().unwrap().get(i)
        );
    }

    // EMA(5) nested on SMA(10): price-axis overlay must inherit is_overlay == true
    let nested_overlay = eval_nested_ohlcv("ema", &[5.0], "sma", &[10.0], 0, &view)?;
    assert!(nested_overlay.is_overlay);
    assert_eq!(nested_overlay.lookback, 9);

    // Reject nesting an OHLC-requiring indicator like KDJ on a single series
    let err = eval_series("kdj", view.close, &[9.0, 3.0, 3.0]).unwrap_err();
    assert!(matches!(
        err,
        IndicatorError::NotSingleSeries { indicator: "kdj" }
    ));

    // Reject OHLCV auto-binding for 2-series indicators like beta/correl
    let err2 = eval_ohlcv("correl", &view, &[14.0]).unwrap_err();
    assert!(matches!(
        err2,
        IndicatorError::UnsupportedInputSlot {
            indicator: "correl",
            slot: "real2"
        }
    ));
    Ok(())
}

#[test]
fn indicator_workspace_reuses_buffers_with_bit_identical_results() -> Result<(), IndicatorError> {
    let buf = sample_ohlcv(120);
    let view = buf.as_view();
    let mut ws = IndicatorWorkspace::with_capacity(3, 120);

    let expected_macd = eval_ohlcv_indicator(&MACD, &view, &[12.0, 26.0, 9.0])?;
    let ws_macd = ws.eval_ohlcv(&MACD, &view, &[12.0, 26.0, 9.0])?;
    assert_eq!(ws_macd.lookback, expected_macd.lookback);
    assert_eq!(ws_macd.column_count(), 3);
    for c in 0..3 {
        let a = ws_macd.column_slice(c).unwrap();
        let b = expected_macd.columns[c].as_slice();
        for i in 0..buf.len() {
            if b[i].is_nan() {
                assert!(a[i].is_nan());
            } else {
                assert_eq!(a[i], b[i]);
            }
        }
    }

    // Reuse same workspace for EMA, KDJ, and nested SMA(RSI)
    let expected_ema = eval_ohlcv_indicator(&EMA, &view, &[10.0])?;
    let ws_ema = ws.eval_ohlcv(&EMA, &view, &[10.0])?;
    assert_eq!(ws_ema.primary(), expected_ema.primary_slice());

    let expected_kdj = eval_ohlcv_indicator(&KDJ, &view, &[9.0, 3.0, 3.0])?;
    let ws_kdj = ws.eval_ohlcv(&KDJ, &view, &[9.0, 3.0, 3.0])?;
    for c in 0..3 {
        assert_eq!(
            &ws_kdj.column_slice(c).unwrap()[8..],
            &expected_kdj.columns[c].as_slice()[8..]
        );
    }

    let rsi = eval_ohlcv_indicator(&RSI, &view, &[14.0])?;
    let expected_nested = eval_series("sma", rsi.primary_slice(), &[5.0])?;
    let ws_nested = ws.eval_series(&SMA, rsi.primary_slice(), &[5.0])?;
    assert_eq!(ws_nested.lookback, expected_nested.lookback);
    assert_eq!(
        &ws_nested.primary()[18..],
        &expected_nested.primary_slice()[18..]
    );
    Ok(())
}
