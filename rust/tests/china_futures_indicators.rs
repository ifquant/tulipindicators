use tulipindicators::{
    eval_ohlcv, find, Bbi, Bias, Ene, Indicator, IndicatorCategory, IndicatorError, Kdj, OhlcvView,
    Real, Tower,
};

fn assert_close_slice(actual: &[Real], expected: &[Real], tol: Real, label: &str) {
    assert_eq!(actual.len(), expected.len(), "{label} length mismatch");
    for (idx, (&a, &e)) in actual.iter().zip(expected.iter()).enumerate() {
        assert!(
            (a - e).abs() <= tol,
            "{label} mismatch at {idx}: actual={a} expected={e}"
        );
    }
}

#[test]
fn china_futures_kdj_matches_formula_in_place_and_chunked_stream() -> Result<(), IndicatorError> {
    let high: Vec<Real> = (0..40)
        .map(|i| 3500.0 + (i as Real) * 1.5 + ((i as Real) * 0.45).sin() * 18.0 + 6.0)
        .collect();
    let low: Vec<Real> = (0..40)
        .map(|i| 3500.0 + (i as Real) * 1.5 + ((i as Real) * 0.45).sin() * 18.0 - 6.0)
        .collect();
    let close: Vec<Real> = (0..40)
        .map(|i| 3500.0 + (i as Real) * 1.5 + ((i as Real) * 0.45).sin() * 18.0)
        .collect();
    let opts = [9.0, 3.0, 3.0];

    let outs = Kdj.run(&[&high, &low, &close], &opts)?;
    assert_eq!(outs.len(), 3);
    let expected_len = high.len() - 8;
    assert_eq!(outs[0].len(), expected_len);

    // Verify exact J = 3K - 2D identity on every bar.
    for ((&k, &d), &j) in outs[0].iter().zip(outs[1].iter()).zip(outs[2].iter()) {
        assert!((j - (3.0 * k - 2.0 * d)).abs() <= 1e-10);
    }

    // Verify run_in_place matches run bit-for-bit.
    let mut k_buf = vec![0.0; expected_len];
    let mut d_buf = vec![0.0; expected_len];
    let mut j_buf = vec![0.0; expected_len];
    let wrote = Kdj.run_in_place(
        &[&high, &low, &close],
        &opts,
        &mut [&mut k_buf, &mut d_buf, &mut j_buf],
    )?;
    assert_eq!(wrote, expected_len);
    assert_close_slice(&k_buf, &outs[0], 1e-12, "kdj_k in_place");
    assert_close_slice(&d_buf, &outs[1], 1e-12, "kdj_d in_place");
    assert_close_slice(&j_buf, &outs[2], 1e-12, "kdj_j in_place");

    // Verify uneven chunked streaming matches batch output.
    let mut stream = Kdj.create_stream(&opts)?.expect("kdj stream");
    let mut sk = Vec::new();
    let mut sd = Vec::new();
    let mut sj = Vec::new();
    for &(start, end) in &[(0, 5), (5, 13), (13, 27), (27, 40)] {
        let chunk = stream.feed(&[&high[start..end], &low[start..end], &close[start..end]])?;
        sk.extend_from_slice(&chunk[0]);
        sd.extend_from_slice(&chunk[1]);
        sj.extend_from_slice(&chunk[2]);
    }
    assert_close_slice(&sk, &outs[0], 1e-10, "kdj_k stream");
    assert_close_slice(&sd, &outs[1], 1e-10, "kdj_d stream");
    assert_close_slice(&sj, &outs[2], 1e-10, "kdj_j stream");

    let frame = eval_ohlcv("kdj", &OhlcvView::from_hlc(&high, &low, &close), &opts)?;
    assert_eq!(frame.lookback, 8);
    assert_eq!(frame.columns.len(), 3);
    assert_eq!(frame.columns[2].name, "kdj_j");
    assert!(!frame.columns[0].is_valid(7));
    assert!(frame.columns[0].is_valid(8));
    Ok(())
}

#[test]
fn china_futures_bias_bbi_ene_match_exact_math_and_stream() -> Result<(), IndicatorError> {
    let closes: Vec<Real> = (0..48)
        .map(|i| 3400.0 + (i as Real) * 3.0 + ((i as Real) * 0.3).cos() * 15.0)
        .collect();

    // BIAS(6)
    let bias_single = Bias.run_single(&[&closes], &[6.0])?;
    assert_eq!(bias_single.len(), closes.len() - 5);
    let ma0: Real = closes[0..6].iter().sum::<Real>() / 6.0;
    let expected0 = ((closes[5] - ma0) / ma0) * 100.0;
    assert!((bias_single[0] - expected0).abs() <= 1e-10);
    let mut bias_buf = vec![0.0; bias_single.len()];
    assert_eq!(
        Bias.run_in_place(&[&closes], &[6.0], &mut [&mut bias_buf])?,
        bias_single.len()
    );
    assert_close_slice(&bias_buf, &bias_single, 1e-12, "bias in_place");
    let mut bias_stream = Bias.create_stream(&[6.0])?.expect("bias stream");
    let mut bias_streamed = bias_stream.feed_single(&[&closes[..17]])?;
    bias_streamed.extend(bias_stream.feed_single(&[&closes[17..]])?);
    assert_close_slice(&bias_streamed, &bias_single, 1e-10, "bias stream");

    // BBI(3, 6, 12, 24)
    let bbi_single = Bbi.run_single(&[&closes], &[3.0, 6.0, 12.0, 24.0])?;
    assert_eq!(bbi_single.len(), closes.len() - 23);
    let sma = |end: usize, p: usize| -> Real {
        closes[(end + 1 - p)..=end].iter().sum::<Real>() / p as Real
    };
    let expected_bbi0 = 0.25 * (sma(23, 3) + sma(23, 6) + sma(23, 12) + sma(23, 24));
    assert!((bbi_single[0] - expected_bbi0).abs() <= 1e-10);
    let mut bbi_stream = Bbi
        .create_stream(&[3.0, 6.0, 12.0, 24.0])?
        .expect("bbi stream");
    let mut bbi_streamed = bbi_stream.feed_single(&[&closes[..10]])?;
    bbi_streamed.extend(bbi_stream.feed_single(&[&closes[10..30]])?);
    bbi_streamed.extend(bbi_stream.feed_single(&[&closes[30..]])?);
    assert_close_slice(&bbi_streamed, &bbi_single, 1e-10, "bbi stream");

    // ENE(10, 11, 9)
    let ene_outs = Ene.run(&[&closes], &[10.0, 11.0, 9.0])?;
    assert_eq!(ene_outs.len(), 3);
    let ma10_0 = sma(9, 10);
    assert!((ene_outs[0][0] - ma10_0 * 0.91).abs() <= 1e-10);
    assert!((ene_outs[1][0] - ma10_0 * 1.01).abs() <= 1e-10);
    assert!((ene_outs[2][0] - ma10_0 * 1.11).abs() <= 1e-10);
    let mut ene_stream = Ene.create_stream(&[10.0, 11.0, 9.0])?.expect("ene stream");
    let ene_streamed = ene_stream.feed(&[&closes])?;
    assert_close_slice(&ene_streamed[0], &ene_outs[0], 1e-10, "ene_lower stream");
    assert_close_slice(&ene_streamed[1], &ene_outs[1], 1e-10, "ene_middle stream");
    assert_close_slice(&ene_streamed[2], &ene_outs[2], 1e-10, "ene_upper stream");

    assert_eq!(
        find("bbi").unwrap().metadata().category,
        IndicatorCategory::Overlay
    );
    assert_eq!(
        find("ene").unwrap().metadata().category,
        IndicatorCategory::Overlay
    );
    assert_eq!(
        find("bias").unwrap().metadata().category,
        IndicatorCategory::Indicator
    );
    Ok(())
}

#[test]
fn china_futures_tower_tracks_price_scale_reversals_and_stream_parity() -> Result<(), IndicatorError>
{
    let closes: Vec<Real> = vec![
        100.0, 102.0, 105.0, // rising warmup (bullish)
        104.0, // stays bullish: >= prev 3-bar low (100.0) -> pivot = 100.0
        99.0,  // breaks < prev 3-bar low (102.0) -> flips bearish -> pivot = 105.0
        103.0, // stays bearish: <= prev 3-bar high (105.0) -> pivot = 105.0
        106.0, // breaks > prev 3-bar high (104.0) -> flips bullish -> pivot = 99.0
    ];

    let outs = Tower.run(&[&closes], &[3.0])?;
    assert_eq!(outs.len(), 2);
    assert_close_slice(&outs[0], &[104.0, 99.0, 103.0, 106.0], 1e-12, "tower_line");
    assert_close_slice(&outs[1], &[100.0, 105.0, 105.0, 99.0], 1e-12, "tower_pivot");

    // In-place & chunked stream parity
    let mut line_buf = vec![0.0; 4];
    let mut pivot_buf = vec![0.0; 4];
    assert_eq!(
        Tower.run_in_place(&[&closes], &[3.0], &mut [&mut line_buf, &mut pivot_buf])?,
        4
    );
    assert_close_slice(&line_buf, &outs[0], 1e-12, "tower_line in_place");
    assert_close_slice(&pivot_buf, &outs[1], 1e-12, "tower_pivot in_place");

    let mut stream = Tower.create_stream(&[3.0])?.expect("tower stream");
    let mut sl = Vec::new();
    let mut sp = Vec::new();
    for &(start, end) in &[(0, 2), (2, 5), (5, 7)] {
        let chunk = stream.feed(&[&closes[start..end]])?;
        sl.extend_from_slice(&chunk[0]);
        sp.extend_from_slice(&chunk[1]);
    }
    assert_close_slice(&sl, &outs[0], 1e-12, "tower_line stream");
    assert_close_slice(&sp, &outs[1], 1e-12, "tower_pivot stream");
    assert_eq!(
        find("tower").unwrap().metadata().category,
        IndicatorCategory::Overlay
    );
    Ok(())
}
