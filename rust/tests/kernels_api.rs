use tulipindicators::{
    run_candles, run_candles_ohlcv, slice_stddev, BarSample, CandleConfig, CnSmaKernel, EmaKernel,
    EwmaVolKernel, Indicator, OhlcvBuf, Real, RollingMinMaxKernel, RollingStdDevKernel, Wilders,
    WildersKernel, TC_ALL,
};

fn assert_send<T: Send>() {}
fn assert_clone<T: Clone>() {}

fn sample_prices(len: usize) -> Vec<Real> {
    (0..len)
        .map(|i| {
            let x = i as Real;
            3500.0 + x * 0.45 + (x * 0.21).sin() * 18.0 + (x * 0.07).cos() * 9.0
        })
        .collect()
}

#[test]
fn kernels_are_send_and_clone() {
    assert_send::<EmaKernel>();
    assert_clone::<EmaKernel>();
    assert_send::<CnSmaKernel>();
    assert_clone::<CnSmaKernel>();
    assert_send::<WildersKernel>();
    assert_clone::<WildersKernel>();
    assert_send::<RollingMinMaxKernel>();
    assert_clone::<RollingMinMaxKernel>();
    assert_send::<RollingStdDevKernel>();
    assert_clone::<RollingStdDevKernel>();
    assert_send::<EwmaVolKernel>();
    assert_clone::<EwmaVolKernel>();
}

#[test]
fn ema_kernel_matches_reference_supports_preview_and_replace_last() {
    let prices = sample_prices(80);
    let period = 12;
    let alpha = 2.0 / (period as Real + 1.0);

    let mut expected = Vec::with_capacity(prices.len());
    let mut acc = prices[0];
    expected.push(acc);
    for &p in &prices[1..] {
        acc = alpha * p + (1.0 - alpha) * acc;
        expected.push(acc);
    }

    assert_eq!(EmaKernel::eval_vec(&prices, period), expected);

    let mut kernel = EmaKernel::new(period);
    for (idx, &p) in prices.iter().enumerate() {
        let previewed = kernel.preview(p);
        // Wild shock preview does not mutate state
        let _ = kernel.preview(p + 999.0);
        let committed = kernel.step(p);
        assert_eq!(previewed.to_bits(), expected[idx].to_bits());
        assert_eq!(committed.to_bits(), expected[idx].to_bits());
    }

    // replace_last revises forming bar from prev without drift
    let revised = kernel.replace_last(prices[79] + 25.0);
    let restored = kernel.replace_last(prices[79]);
    assert_ne!(revised.to_bits(), expected[79].to_bits());
    assert_eq!(restored.to_bits(), expected[79].to_bits());
}

#[test]
fn cn_sma_kernel_matches_tb_and_kdj_seeded_semantics() {
    let prices = sample_prices(64);
    let period = 9;
    let weight: Real = 3.0;
    let n = period as Real;
    let m = weight.clamp(0.01, n);

    let mut y = prices[0];
    for &x in &prices[1..] {
        y = (m * x + (n - m) * y) / n;
    }
    assert_eq!(
        CnSmaKernel::eval_last(&prices, period, weight).to_bits(),
        y.to_bits()
    );

    let mut k = CnSmaKernel::new(period, weight);
    for &x in &prices[..63] {
        k.step(x);
    }
    assert_eq!(k.preview(prices[63]).to_bits(), y.to_bits());
    assert_eq!(k.step(prices[63]).to_bits(), y.to_bits());
    let _ = k.replace_last(prices[63] - 40.0);
    assert_eq!(k.replace_last(prices[63]).to_bits(), y.to_bits());

    // Pre-seeded variant (e.g. KDJ seeded at 50.0)
    let mut kdj_k = CnSmaKernel::with_seed(3, 1.0, 50.0);
    let first = kdj_k.step(80.0);
    assert!((first - (1.0 * 80.0 + 2.0 * 50.0) / 3.0).abs() < 1e-12);
}

#[test]
fn wilders_kernel_matches_tulip_wilders_and_previews_cleanly() {
    let prices = sample_prices(80);
    let period = 14;
    let expected = Wilders
        .run_single(&[&prices], &[period as Real])
        .expect("wilders batch");

    let mut kernel = WildersKernel::new(period);
    let mut out = Vec::new();
    for &p in &prices {
        let preview = kernel.preview(p);
        let _ = kernel.preview(p + 500.0);
        let stepped = kernel.step(p);
        assert_eq!(preview, stepped);
        if let Some(v) = stepped {
            out.push(v);
        }
    }
    assert_eq!(out.len(), expected.len());
    for (a, b) in out.iter().zip(expected.iter()) {
        assert!((a - b).abs() < 1e-12);
    }
}

#[test]
fn rolling_minmax_kernel_matches_naive_o_nl_donchian_bit_for_bit() {
    let prices = sample_prices(120);
    let period = 20;
    let mut kernel = RollingMinMaxKernel::new(period);

    for (i, &p) in prices.iter().enumerate() {
        let start = i.saturating_sub(period - 1);
        let window = &prices[start..=i];
        let naive_min = window.iter().copied().fold(Real::INFINITY, Real::min);
        let naive_max = window.iter().copied().fold(Real::NEG_INFINITY, Real::max);

        // Zero-clone O(1) preview matches exact next window without mutating
        let preview_partial = kernel.preview_partial(p);
        let _ = kernel.preview_partial(p + 1000.0);
        let _ = kernel.preview_partial(p - 1000.0);
        assert_eq!(preview_partial, (naive_min, naive_max));

        let full_preview = kernel.preview(p);
        let (k_min, k_max) = kernel.step_partial(p);
        assert_eq!(k_min.to_bits(), naive_min.to_bits());
        assert_eq!(k_max.to_bits(), naive_max.to_bits());
        if i + 1 >= period {
            assert_eq!(full_preview, Some((naive_min, naive_max)));
        } else {
            assert_eq!(full_preview, None);
        }
    }
}

#[test]
fn rolling_stddev_kernel_supports_population_and_sample_ddof() {
    let prices = sample_prices(60);
    let period = 10;

    for ddof in [0usize, 1usize] {
        let mut kernel = RollingStdDevKernel::new(period, ddof);
        for (i, &p) in prices.iter().enumerate() {
            let preview = kernel.preview(p);
            let _ = kernel.preview(p + 1000.0);
            let actual = kernel.step(p);
            if i + 1 < period {
                assert_eq!(preview, None);
                assert_eq!(actual, None);
            } else {
                let window = &prices[(i + 1 - period)..=i];
                let expected = slice_stddev(window, ddof).expect("stddev");
                assert!((preview.unwrap() - expected).abs() < 1e-11);
                assert!((actual.unwrap() - expected).abs() < 1e-11);
            }
        }
    }
}

#[test]
fn ewma_vol_kernel_matches_carver_batch_and_live_dynamic_floor() {
    let prices = sample_prices(90);
    let span = 25;
    let alpha = 2.0 / (span as Real + 1.0);
    let floor = (prices[0].abs() * 0.002).max(1e-6);

    let mut expected_batch = Vec::with_capacity(prices.len());
    let mut var = floor * floor;
    expected_batch.push(floor);
    for i in 1..prices.len() {
        let diff = prices[i] - prices[i - 1];
        var = alpha * diff * diff + (1.0 - alpha) * var;
        expected_batch.push(var.sqrt().max(floor));
    }

    assert_eq!(EwmaVolKernel::eval_vec(&prices, span), expected_batch);

    let mut live_kernel = EwmaVolKernel::new(span);
    let mut live_var = floor * floor;
    for (i, &p) in prices.iter().enumerate() {
        let cur_floor = (p.abs() * 0.002).max(1e-6);
        let expected_live = if i == 0 {
            cur_floor
        } else {
            let diff = p - prices[i - 1];
            live_var = alpha * diff * diff + (1.0 - alpha) * live_var;
            live_var.sqrt().max(cur_floor)
        };
        let preview = live_kernel.preview_dynamic_floor(p);
        let _ = live_kernel.preview_dynamic_floor(p + 800.0);
        let actual = live_kernel.step_dynamic_floor(p);
        assert_eq!(preview.to_bits(), expected_live.to_bits());
        assert_eq!(actual.to_bits(), expected_live.to_bits());
    }
}

#[test]
fn run_candles_ohlcv_matches_run_candles() {
    let mut ohlcv = OhlcvBuf::with_capacity(40);
    let mut prev: Real = 100.0;
    for i in 0..40 {
        let x = i as Real;
        let open = prev;
        let close = if i % 7 == 0 {
            open // doji
        } else {
            open + (x * 0.7).sin() * 3.0
        };
        let high = open.max(close) + 1.2 + (x * 0.3).cos().abs();
        let low = open.min(close) - 1.1 - (x * 0.5).sin().abs();
        ohlcv.push(BarSample::new(open, high, low, close, 500.0));
        prev = close;
    }

    let view = ohlcv.as_view();
    let cfg = CandleConfig::default();
    let via_view = run_candles_ohlcv(&view, TC_ALL, &cfg).expect("run_candles_ohlcv");
    let via_raw = run_candles(TC_ALL, &[view.open, view.high, view.low, view.close], &cfg)
        .expect("run_candles");
    assert_eq!(via_view, via_raw);
    assert!(via_view.count() > 0);
}
