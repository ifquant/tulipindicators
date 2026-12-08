use tulipindicators::{BarSample, OhlcvBuf, Real, RealtimeEngine};

fn main() -> Result<(), tulipindicators::IndicatorError> {
    let mut ohlcv = OhlcvBuf::with_capacity(96);
    for index in 0..96 {
        let x = index as Real;
        let close = 100.0 + x * 0.35 + (x * 0.19).sin() * 2.5 + (x * 0.07).cos() * 1.25;
        ohlcv.push(BarSample::new(
            close - 0.3,
            close + 0.8,
            close - 0.9,
            close,
            1000.0,
        ));
    }

    let mut engine = RealtimeEngine::from_name("rsi", &[14.0])?;
    let seeded = engine.seed_ohlcv(&ohlcv.as_view())?;
    assert_eq!(seeded.input_len, 96);

    let mut preview = [0.0; 1];
    let forming = BarSample::new(134.0, 136.5, 133.5, 136.0, 420.0);
    assert!(engine.preview_bar(forming, &mut preview)?);

    let mut committed = [0.0; 1];
    let closed = BarSample::new(134.0, 136.5, 133.5, 135.2, 1100.0);
    assert!(engine.commit_bar(closed, &mut committed)?);
    assert!(engine.latest().is_some());

    Ok(())
}
