use tulipindicators::{
    eval_nested_ohlcv, eval_ohlcv, registry, BarSample, ChainedRealtime, IndicatorStream,
    InputSlot, OhlcvBuf, Real, RealtimeEngine, MAX_INDICATOR_INPUTS, MAX_INDICATOR_OUTPUTS,
};

fn assert_send<T: Send>() {}
fn assert_clone<T: Clone>() {}

fn sample_ohlcv(len: usize) -> OhlcvBuf {
    let mut buf = OhlcvBuf::with_capacity(len);
    let mut prev: Real = 3500.0;
    for i in 0..len {
        let x = i as Real;
        let close = (prev + (x * 0.17).sin() * 14.0 + (x * 0.05).cos() * 7.5 + 0.4).max(50.0);
        let open = prev;
        let high = open.max(close) + 4.0 + (x * 0.11).sin().abs() * 5.0;
        let low = (open.min(close) - 4.0 - (x * 0.13).cos().abs() * 4.5).max(1.0);
        let volume = 1200.0 + (i % 29) as Real * 95.0;
        buf.push(BarSample::new(open, high, low, close, volume));
        prev = close;
    }
    buf
}

fn assert_close(indicator: &str, col: usize, row: usize, actual: Real, expected: Real, tol: Real) {
    if expected.is_nan() {
        assert!(
            actual.is_nan(),
            "{indicator}[{col}][{row}]: expected NaN, got {actual}"
        );
        return;
    }
    if expected.is_infinite() {
        assert_eq!(
            actual, expected,
            "{indicator}[{col}][{row}]: expected {expected}, got {actual}"
        );
        return;
    }
    let scale = expected.abs().max(1.0);
    let diff = (actual - expected).abs();
    assert!(
        diff <= tol * scale,
        "{indicator}[{col}][{row}]: actual={actual} expected={expected} diff={diff}"
    );
}

#[test]
fn realtime_types_are_send_and_clone() {
    assert_send::<Box<dyn IndicatorStream>>();
    assert_clone::<Box<dyn IndicatorStream>>();
    assert_send::<RealtimeEngine>();
    assert_clone::<RealtimeEngine>();
    assert_send::<ChainedRealtime>();
    assert_clone::<ChainedRealtime>();
}

#[test]
fn all_153_indicators_provide_streaming_and_match_batch() {
    let len = 140;
    let ohlcv = sample_ohlcv(len);
    let view = ohlcv.as_view();
    let alt_series: Vec<Real> = view
        .close
        .iter()
        .enumerate()
        .map(|(i, &c)| c * 0.98 + (i as Real * 0.23).cos() * 9.0)
        .collect();
    let periods_series: Vec<Real> = (0..len).map(|i| 3.0 + (i % 12) as Real).collect();

    let split_seed = 90usize;
    let mut tested = 0usize;

    for indicator in registry::all() {
        let meta = indicator.metadata();
        let options = meta.default_options();
        let (slots, slot_count) = meta.input_slots();

        // 1. Every single indicator must provide a native stream.
        let stream_opt = indicator
            .create_stream(&options)
            .unwrap_or_else(|e| panic!("create_stream failed for {}: {e}", meta.name));
        assert!(
            stream_opt.is_some(),
            "indicator `{}` must provide a native IndicatorStream",
            meta.name
        );

        let full_cols: Vec<&[Real]> = slots[..slot_count]
            .iter()
            .map(|&slot| match slot {
                InputSlot::Open => view.open,
                InputSlot::High => view.high,
                InputSlot::Low => view.low,
                InputSlot::Close | InputSlot::Real => view.close,
                InputSlot::Volume => view.volume,
                InputSlot::Real2 => alt_series.as_slice(),
                InputSlot::Periods => periods_series.as_slice(),
            })
            .collect();

        let expected = indicator
            .run(&full_cols, &options)
            .unwrap_or_else(|e| panic!("batch run failed for {}: {e}", meta.name));
        let lookback = indicator
            .lookback(&options)
            .unwrap_or_else(|e| panic!("lookback failed for {}: {e}", meta.name));

        // 2. Seed first `split_seed` bars via seed_inputs, then step one bar at a time!
        let seed_cols: Vec<&[Real]> = full_cols.iter().map(|s| &s[..split_seed]).collect();
        let mut engine = RealtimeEngine::new(indicator, &options)
            .unwrap_or_else(|e| panic!("RealtimeEngine::new failed for {}: {e}", meta.name));
        let seeded = engine
            .seed_inputs(&seed_cols)
            .unwrap_or_else(|e| panic!("seed_inputs failed for {}: {e}", meta.name));

        let out_count = meta.output_names.len();
        assert_eq!(seeded.columns.len(), out_count);
        for (col_idx, col) in seeded.columns.iter().enumerate() {
            for row in 0..split_seed {
                if row < lookback {
                    assert!(
                        col.values[row].is_nan(),
                        "{}[{col_idx}][{row}] should be NaN during warmup",
                        meta.name
                    );
                } else {
                    assert_close(
                        meta.name,
                        col_idx,
                        row,
                        col.values[row],
                        expected[col_idx][row - lookback],
                        1e-10,
                    );
                }
            }
        }

        // 3. Step remaining bars via commit_inputs and verify exact match against batch.
        let mut row_in = [0.0; MAX_INDICATOR_INPUTS];
        let mut row_out = [0.0; MAX_INDICATOR_OUTPUTS];
        for row in split_seed..len {
            for (in_idx, col) in full_cols.iter().enumerate() {
                row_in[in_idx] = col[row];
            }
            let ready = engine
                .commit_inputs(&row_in[..slot_count], &mut row_out[..out_count])
                .unwrap_or_else(|e| panic!("commit_inputs failed for {}: {e}", meta.name));
            assert_eq!(
                ready,
                row >= lookback,
                "{}: readiness mismatch at row {row}",
                meta.name
            );
            if ready {
                for col_idx in 0..out_count {
                    assert_close(
                        meta.name,
                        col_idx,
                        row,
                        row_out[col_idx],
                        expected[col_idx][row - lookback],
                        1e-10,
                    );
                }
            }
        }

        // 4. Verify short seed (< lookback) followed by commit_inputs still matches batch.
        if lookback > 2 && lookback + 10 < len {
            let short_seed = lookback - 2;
            let short_cols: Vec<&[Real]> = full_cols.iter().map(|s| &s[..short_seed]).collect();
            let mut short_engine = RealtimeEngine::new(indicator, &options).expect("short engine");
            let short_frame = short_engine.seed_inputs(&short_cols).expect("short seed");
            assert!(!short_engine.is_ready());
            assert!(short_frame.columns[0].values.iter().all(|v| v.is_nan()));
            for row in short_seed..(lookback + 8) {
                for (in_idx, col) in full_cols.iter().enumerate() {
                    row_in[in_idx] = col[row];
                }
                let ready = short_engine
                    .commit_inputs(&row_in[..slot_count], &mut row_out[..out_count])
                    .expect("short step");
                assert_eq!(ready, row >= lookback);
                if ready {
                    for col_idx in 0..out_count {
                        assert_close(
                            meta.name,
                            col_idx,
                            row,
                            row_out[col_idx],
                            expected[col_idx][row - lookback],
                            1e-10,
                        );
                    }
                }
            }
        }

        tested += 1;
    }

    assert_eq!(tested, 153);
}

#[test]
fn preview_bar_never_mutates_closed_state_across_fluctuating_ticks() {
    let ohlcv = sample_ohlcv(120);
    let view = ohlcv.as_view();
    let prefix = tulipindicators::OhlcvView::new(
        &view.open[..119],
        &view.high[..119],
        &view.low[..119],
        &view.close[..119],
        &view.volume[..119],
    );
    let final_bar = view.bar_at(119).expect("final bar");

    let cases: &[(&str, &[Real])] = &[
        ("ema", &[12.0]),
        ("rsi", &[14.0]),
        ("macd", &[12.0, 26.0, 9.0]),
        ("bbands", &[20.0, 2.0]),
        ("kdj", &[9.0, 3.0, 3.0]),
        ("atr", &[14.0]),
        ("psar", &[0.02, 0.2]),
        ("sarext", &[0.0, 0.0, 0.02, 0.02, 0.2, 0.02, 0.02, 0.2]),
        ("t3", &[5.0, 0.7]),
        ("alma", &[9.0, 0.85, 6.0]),
        ("macdext", &[12.0, 0.0, 26.0, 2.0, 9.0, 1.0]),
        ("ht_trendline", &[]),
        ("ht_sine", &[]),
        ("imi", &[14.0]),
    ];

    for &(name, options) in cases {
        let mut engine = RealtimeEngine::from_name(name, options).expect("engine");
        let _ = engine.seed_ohlcv(&prefix).expect("seed");
        let before_count = engine.count();
        let before_latest = engine.latest().map(<[Real]>::to_vec);

        let out_count = engine.output_count();
        let mut preview_out = [Real::NAN; MAX_INDICATOR_OUTPUTS];

        // Fire 10 wild fluctuating intrabar ticks on the forming bar.
        for tick in 0..10 {
            let shock = if tick % 2 == 0 { 180.0 } else { -160.0 } + tick as Real * 11.0;
            let forming = BarSample::new(
                final_bar.open,
                (final_bar.high + shock.abs()).max(final_bar.open),
                (final_bar.low - shock.abs()).max(1.0),
                (final_bar.close + shock).max(1.0),
                final_bar.volume * (0.2 + tick as Real * 0.1),
            );
            let ready = engine
                .preview_bar(forming, &mut preview_out[..out_count])
                .expect("preview");
            assert!(ready, "{name} should be ready for forming bar preview");
            assert_eq!(engine.count(), before_count);
            assert_eq!(engine.latest().map(<[Real]>::to_vec), before_latest);
        }

        // Now preview the exact final bar and verify it matches full batch eval_ohlcv.
        let ready_preview = engine
            .preview_bar(final_bar, &mut preview_out[..out_count])
            .expect("exact preview");
        assert!(ready_preview);

        let mut commit_out = [Real::NAN; MAX_INDICATOR_OUTPUTS];
        let ready_commit = engine
            .commit_bar(final_bar, &mut commit_out[..out_count])
            .expect("commit");
        assert!(ready_commit);

        let batch = eval_ohlcv(name, &view, options).expect("full batch");
        for col in 0..out_count {
            let expected = batch.columns[col].values[119];
            assert_close(name, col, 119, preview_out[col], expected, 1e-11);
            assert_close(name, col, 119, commit_out[col], expected, 1e-11);
        }
    }
}

#[test]
fn chained_realtime_matches_eval_nested_ohlcv_and_previews_cleanly() {
    let ohlcv = sample_ohlcv(100);
    let view = ohlcv.as_view();
    let prefix = tulipindicators::OhlcvView::new(
        &view.open[..99],
        &view.high[..99],
        &view.low[..99],
        &view.close[..99],
        &view.volume[..99],
    );
    let final_bar = view.bar_at(99).expect("final bar");

    let mut chained =
        ChainedRealtime::new("sma", &[5.0], "rsi", &[14.0], 0).expect("SMA(RSI(14), 5)");
    assert!(!chained.is_overlay());

    let seeded = chained.seed_ohlcv(&prefix).expect("seed chained");
    let expected_full =
        eval_nested_ohlcv("sma", &[5.0], "rsi", &[14.0], 0, &view).expect("batch nested");
    assert_eq!(seeded.is_overlay, expected_full.is_overlay);

    for row in 0..99 {
        assert_close(
            "sma(rsi)",
            0,
            row,
            seeded.columns[0].values[row],
            expected_full.columns[0].values[row],
            1e-11,
        );
    }

    // Wild intrabar previews must not drift closed state.
    let mut tmp = [0.0; 1];
    for shock in [-200.0, 250.0, -90.0, 120.0] {
        let forming = BarSample::new(
            final_bar.open,
            final_bar.high + 300.0,
            (final_bar.low - 250.0).max(1.0),
            (final_bar.close + shock).max(1.0),
            final_bar.volume,
        );
        assert!(chained.preview_bar(forming, &mut tmp).expect("preview"));
    }

    let mut preview_final = [0.0; 1];
    assert!(chained
        .preview_bar(final_bar, &mut preview_final)
        .expect("final preview"));
    let mut commit_final = [0.0; 1];
    assert!(chained
        .commit_bar(final_bar, &mut commit_final)
        .expect("final commit"));

    let expected_last = expected_full.columns[0].values[99];
    assert_close("sma(rsi)", 0, 99, preview_final[0], expected_last, 1e-11);
    assert_close("sma(rsi)", 0, 99, commit_final[0], expected_last, 1e-11);
}

#[test]
fn new_ta_lib_streams_match_batch_across_all_modes() {
    let ohlcv = sample_ohlcv(140);
    let view = ohlcv.as_view();
    let periods: Vec<Real> = (0..140).map(|i| 3.0 + (i % 7) as Real).collect();

    // All 9 TA-Lib MA types for `ma`
    for ma_type in 0..=8 {
        let options = [5.0, ma_type as Real];
        let batch = eval_ohlcv("ma", &view, &options).expect("ma batch");
        let mut engine = RealtimeEngine::from_name("ma", &options).expect("ma stream");
        let seeded = engine
            .seed_ohlcv(&tulipindicators::OhlcvView::from_close(&view.close[..100]))
            .expect("ma seed");
        for i in 0..100 {
            assert_close(
                "ma",
                ma_type,
                i,
                seeded.columns[0].values[i],
                batch.columns[0].values[i],
                1e-10,
            );
        }
        let mut out = [0.0; 1];
        for i in 100..140 {
            assert!(engine
                .commit_value(view.close[i], &mut out)
                .expect("ma step"));
            assert_close("ma", ma_type, i, out[0], batch.columns[0].values[i], 1e-10);
        }
    }

    // `mavp` across SMA (0), EMA (1), and MAMA (7)
    for ma_type in [0.0, 1.0, 7.0] {
        let options = [2.0, 10.0, ma_type];
        let ind = registry::find("mavp").expect("mavp");
        let expected = ind
            .run(&[view.close, &periods], &options)
            .expect("mavp batch");
        let lookback = ind.lookback(&options).expect("lookback");
        let mut engine = RealtimeEngine::new(ind, &options).expect("mavp stream");
        let _ = engine
            .seed_inputs(&[&view.close[..90], &periods[..90]])
            .expect("mavp seed");
        let mut out = [0.0; 1];
        for i in 90..140 {
            let ready = engine
                .commit_inputs(&[view.close[i], periods[i]], &mut out)
                .expect("mavp step");
            assert_eq!(ready, i >= lookback);
            if ready {
                assert_close(
                    "mavp",
                    ma_type as usize,
                    i,
                    out[0],
                    expected[0][i - lookback],
                    1e-10,
                );
            }
        }
    }

    // `macdext` plain EMA and mixed MA types
    for options in [
        [12.0, 1.0, 26.0, 1.0, 9.0, 1.0],
        [12.0, 0.0, 26.0, 2.0, 9.0, 8.0],
    ] {
        let batch = eval_ohlcv("macdext", &view, &options).expect("macdext batch");
        let mut engine = RealtimeEngine::from_name("macdext", &options).expect("macdext stream");
        let _ = engine
            .seed_ohlcv(&tulipindicators::OhlcvView::from_close(&view.close[..100]))
            .expect("seed");
        let mut out = [0.0; 3];
        for i in 100..140 {
            assert!(engine
                .commit_value(view.close[i], &mut out)
                .expect("macdext step"));
            for (col, &val) in out.iter().enumerate() {
                assert_close("macdext", col, i, val, batch.columns[col].values[i], 1e-10);
            }
        }
    }

    // `sarext` across auto / positive / negative start_value and non-zero offset_on_reverse
    for options in [
        [0.0, 0.0, 0.02, 0.02, 0.2, 0.02, 0.02, 0.2],
        [3400.0, 0.01, 0.02, 0.02, 0.2, 0.02, 0.02, 0.2],
        [-3600.0, 0.01, 0.02, 0.02, 0.2, 0.02, 0.02, 0.2],
    ] {
        let batch = eval_ohlcv("sarext", &view, &options).expect("sarext batch");
        let mut engine = RealtimeEngine::from_name("sarext", &options).expect("sarext stream");
        let prefix = tulipindicators::OhlcvView::new(
            &view.open[..80],
            &view.high[..80],
            &view.low[..80],
            &view.close[..80],
            &view.volume[..80],
        );
        let _ = engine.seed_ohlcv(&prefix).expect("sarext seed");
        let mut out = [0.0; 1];
        for i in 80..140 {
            assert!(engine
                .commit_bar(view.bar_at(i).expect("bar"), &mut out)
                .expect("sarext step"));
            assert_close("sarext", 0, i, out[0], batch.columns[0].values[i], 1e-10);
        }
    }
}
