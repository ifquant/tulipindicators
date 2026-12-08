use tulipindicators::{
    Adx, Adxr, Atr, Di, Dm, Dx, Ema, Indicator, IndicatorError, IndicatorState, Macd, Natr, Ppo,
    Real, Rsi, Sma, Stoch, Wilders,
};

const EPSILON: Real = 1e-12;

fn assert_real_eq(left: Real, right: Real) {
    let diff = (left - right).abs();
    assert!(
        diff <= EPSILON,
        "expected {right}, got {left}, diff {diff} exceeds epsilon {EPSILON}"
    );
}

fn assert_option_real_eq(left: Option<Real>, right: Option<Real>) {
    match (left, right) {
        (Some(left), Some(right)) => assert_real_eq(left, right),
        (None, None) => {}
        (left, right) => panic!("expected {right:?}, got {left:?}"),
    }
}

fn assert_option_pair_eq(left: Option<(Real, Real)>, right: Option<(Real, Real)>) {
    match (left, right) {
        (Some((left0, left1)), Some((right0, right1))) => {
            assert_real_eq(left0, right0);
            assert_real_eq(left1, right1);
        }
        (None, None) => {}
        (left, right) => panic!("expected {right:?}, got {left:?}"),
    }
}

fn close_series() -> Vec<Real> {
    (0..96)
        .map(|index| {
            let x = index as Real;
            100.0 + x * 0.35 + (x * 0.19).sin() * 2.5 + (x * 0.07).cos() * 1.25
        })
        .collect()
}

fn high_low_series() -> (Vec<Real>, Vec<Real>) {
    let high = (0..96)
        .map(|index| {
            let x = index as Real;
            120.0 + x * 0.21 + (x * 0.11).sin() * 3.0 + 1.8
        })
        .collect();
    let low = (0..96)
        .map(|index| {
            let x = index as Real;
            118.0 + x * 0.19 + (x * 0.09).cos() * 2.0 - 1.6
        })
        .collect();
    (high, low)
}

fn high_low_close_series() -> (Vec<Real>, Vec<Real>, Vec<Real>) {
    let high = (0..96)
        .map(|index| {
            let x = index as Real;
            120.0 + x * 0.18 + (x * 0.11).sin() * 2.6 + 1.4
        })
        .collect();
    let low = (0..96)
        .map(|index| {
            let x = index as Real;
            117.0 + x * 0.16 + (x * 0.07).cos() * 2.1 - 1.3
        })
        .collect();
    let close = (0..96)
        .map(|index| {
            let x = index as Real;
            118.5 + x * 0.17 + (x * 0.13).sin() * 1.8 + (x * 0.05).cos() * 0.9
        })
        .collect();
    (high, low, close)
}

#[test]
fn state_constructors_reject_zero_history_capacity() {
    let expected = IndicatorError::InvalidOption {
        indicator: "rsi",
        option: "history_capacity",
        value: 0.0,
        reason: "must be greater than zero",
    };

    let typed_error = match Rsi::state(&[14.0], 0) {
        Ok(_) => panic!("typed state should reject zero history"),
        Err(error) => error,
    };
    assert_eq!(typed_error, expected);
}

#[test]
fn rsi_state_seed_and_indexed_history_match_batch_output() {
    let input = close_series();
    let options = [14.0];
    let expected = Rsi.run_single(&[&input], &options).expect("rsi batch");

    let mut state = Rsi::state(&options, expected.len()).expect("rsi state");
    let produced = state.seed(&input).expect("rsi seed");
    assert_eq!(produced, expected.len());
    assert_eq!(state.len(), expected.len());
    assert_option_real_eq(state.latest(), expected.last().copied());

    for index in 0..expected.len() {
        assert_option_real_eq(state.get(index), Some(expected[expected.len() - 1 - index]));
    }

    state.reset();
    assert_eq!(state.len(), 0);
    assert!(!state.is_ready());
}

#[test]
fn dm_state_seed_and_indexed_history_match_batch_output() {
    let (high, low) = high_low_series();
    let options = [14.0];
    let batch = Dm.run(&[&high, &low], &options).expect("dm batch");
    let expected_plus = &batch[0];
    let expected_minus = &batch[1];

    let inputs: Vec<(Real, Real)> = high.iter().copied().zip(low.iter().copied()).collect();
    let mut state = Dm::state(&options, expected_plus.len()).expect("dm state");
    let produced = state.seed(&inputs).expect("dm seed");
    assert_eq!(produced, expected_plus.len());
    assert_eq!(state.len(), expected_plus.len());
    assert_option_pair_eq(
        state.latest(),
        Some((
            *expected_plus.last().expect("plus latest"),
            *expected_minus.last().expect("minus latest"),
        )),
    );

    for index in 0..expected_plus.len() {
        assert_option_pair_eq(
            state.get(index),
            Some((
                expected_plus[expected_plus.len() - 1 - index],
                expected_minus[expected_minus.len() - 1 - index],
            )),
        );
    }

    state.reset();
    assert_eq!(state.len(), 0);
    assert!(!state.is_ready());
}

#[test]
fn ema_state_seed_and_indexed_history_match_batch_output() {
    let input = close_series();
    let options = [12.0];
    let expected = Ema.run_single(&[&input], &options).expect("ema batch");

    let mut state = Ema::state(&options, expected.len()).expect("ema state");
    let produced = state.seed(&input).expect("ema seed");
    assert_eq!(produced, expected.len());
    assert_eq!(state.len(), expected.len());
    assert_option_real_eq(state.latest(), expected.last().copied());

    for index in 0..expected.len() {
        assert_option_real_eq(state.get(index), Some(expected[expected.len() - 1 - index]));
    }
}

#[test]
fn sma_state_seed_and_indexed_history_match_batch_output() {
    let input = close_series();
    let options = [10.0];
    let expected = Sma.run_single(&[&input], &options).expect("sma batch");

    let mut state = Sma::state(&options, expected.len()).expect("sma state");
    let produced = state.seed(&input).expect("sma seed");
    assert_eq!(produced, expected.len());
    assert_eq!(state.len(), expected.len());
    assert_option_real_eq(state.latest(), expected.last().copied());

    for index in 0..expected.len() {
        assert_option_real_eq(state.get(index), Some(expected[expected.len() - 1 - index]));
    }
}

#[test]
fn atr_state_seed_and_indexed_history_match_batch_output() {
    let (high, low, close) = high_low_close_series();
    let options = [14.0];
    let expected = Atr
        .run_single(&[&high, &low, &close], &options)
        .expect("atr batch");

    let inputs: Vec<(Real, Real, Real)> = high
        .iter()
        .copied()
        .zip(low.iter().copied())
        .zip(close.iter().copied())
        .map(|((high, low), close)| (high, low, close))
        .collect();
    let mut state = Atr::state(&options, expected.len()).expect("atr state");
    let produced = state.seed(&inputs).expect("atr seed");
    assert_eq!(produced, expected.len());
    assert_eq!(state.len(), expected.len());
    assert_option_real_eq(state.latest(), expected.last().copied());

    for index in 0..expected.len() {
        assert_option_real_eq(state.get(index), Some(expected[expected.len() - 1 - index]));
    }
}

#[test]
fn macd_state_seed_and_indexed_history_match_batch_output() {
    let input = close_series();
    let options = [12.0, 26.0, 9.0];
    let batch = Macd.run(&[&input], &options).expect("macd batch");
    let expected_macd = &batch[0];
    let expected_signal = &batch[1];
    let expected_hist = &batch[2];

    let mut state = Macd::state(&options, expected_macd.len()).expect("macd state");
    let produced = state.seed(&input).expect("macd seed");
    assert_eq!(produced, expected_macd.len());
    assert_eq!(state.len(), expected_macd.len());
    assert_option_pair_eq(
        state.latest().map(|(macd, signal, _)| (macd, signal)),
        Some((
            *expected_macd.last().expect("macd latest"),
            *expected_signal.last().expect("signal latest"),
        )),
    );
    assert_option_real_eq(
        state.latest().map(|(_, _, hist)| hist),
        expected_hist.last().copied(),
    );

    for index in 0..expected_macd.len() {
        let actual = state.get(index);
        let expected = Some((
            expected_macd[expected_macd.len() - 1 - index],
            expected_signal[expected_signal.len() - 1 - index],
            expected_hist[expected_hist.len() - 1 - index],
        ));
        match (actual, expected) {
            (Some((am, asg, ah)), Some((em, es, eh))) => {
                assert_real_eq(am, em);
                assert_real_eq(asg, es);
                assert_real_eq(ah, eh);
            }
            (left, right) => panic!("expected {right:?}, got {left:?}"),
        }
    }
}

#[test]
fn wilders_state_seed_and_indexed_history_match_batch_output() {
    let input = close_series();
    let options = [14.0];
    let expected = Wilders
        .run_single(&[&input], &options)
        .expect("wilders batch");

    let mut state = Wilders::state(&options, expected.len()).expect("wilders state");
    let produced = state.seed(&input).expect("wilders seed");
    assert_eq!(produced, expected.len());
    assert_eq!(state.len(), expected.len());
    assert_option_real_eq(state.latest(), expected.last().copied());

    for index in 0..expected.len() {
        assert_option_real_eq(state.get(index), Some(expected[expected.len() - 1 - index]));
    }
}

#[test]
fn natr_state_seed_and_indexed_history_match_batch_output() {
    let (high, low, close) = high_low_close_series();
    let options = [14.0];
    let expected = Natr
        .run_single(&[&high, &low, &close], &options)
        .expect("natr batch");

    let inputs: Vec<(Real, Real, Real)> = high
        .iter()
        .copied()
        .zip(low.iter().copied())
        .zip(close.iter().copied())
        .map(|((high, low), close)| (high, low, close))
        .collect();
    let mut state = Natr::state(&options, expected.len()).expect("natr state");
    let produced = state.seed(&inputs).expect("natr seed");
    assert_eq!(produced, expected.len());
    assert_eq!(state.len(), expected.len());
    assert_option_real_eq(state.latest(), expected.last().copied());

    for index in 0..expected.len() {
        assert_option_real_eq(state.get(index), Some(expected[expected.len() - 1 - index]));
    }
}

#[test]
fn ppo_state_seed_and_indexed_history_match_batch_output() {
    let input = close_series();
    let options = [12.0, 26.0];
    let expected = Ppo.run_single(&[&input], &options).expect("ppo batch");

    let mut state = Ppo::state(&options, expected.len()).expect("ppo state");
    let produced = state.seed(&input).expect("ppo seed");
    assert_eq!(produced, expected.len());
    assert_eq!(state.len(), expected.len());
    assert_option_real_eq(state.latest(), expected.last().copied());

    for index in 0..expected.len() {
        assert_option_real_eq(state.get(index), Some(expected[expected.len() - 1 - index]));
    }
}

#[test]
fn stoch_state_seed_and_indexed_history_match_batch_output() {
    let (high, low, close) = high_low_close_series();
    let options = [14.0, 3.0, 3.0];
    let batch = Stoch
        .run(&[&high, &low, &close], &options)
        .expect("stoch batch");
    let expected_k = &batch[0];
    let expected_d = &batch[1];

    let inputs: Vec<(Real, Real, Real)> = high
        .iter()
        .copied()
        .zip(low.iter().copied())
        .zip(close.iter().copied())
        .map(|((high, low), close)| (high, low, close))
        .collect();
    let mut state = Stoch::state(&options, expected_k.len()).expect("stoch state");
    let produced = state.seed(&inputs).expect("stoch seed");
    assert_eq!(produced, expected_k.len());
    assert_eq!(state.len(), expected_k.len());
    assert_option_pair_eq(
        state.latest(),
        Some((
            *expected_k.last().expect("stoch k latest"),
            *expected_d.last().expect("stoch d latest"),
        )),
    );

    for index in 0..expected_k.len() {
        assert_option_pair_eq(
            state.get(index),
            Some((
                expected_k[expected_k.len() - 1 - index],
                expected_d[expected_d.len() - 1 - index],
            )),
        );
    }
}

#[test]
fn dx_state_seed_and_indexed_history_match_batch_output() {
    let (high, low) = high_low_series();
    let options = [14.0];
    let expected = Dx.run_single(&[&high, &low], &options).expect("dx batch");

    let inputs: Vec<(Real, Real)> = high.iter().copied().zip(low.iter().copied()).collect();
    let mut state = Dx::state(&options, expected.len()).expect("dx state");
    let produced = state.seed(&inputs).expect("dx seed");
    assert_eq!(produced, expected.len());
    assert_eq!(state.len(), expected.len());
    assert_option_real_eq(state.latest(), expected.last().copied());

    for index in 0..expected.len() {
        assert_option_real_eq(state.get(index), Some(expected[expected.len() - 1 - index]));
    }
}

#[test]
fn di_state_seed_and_indexed_history_match_batch_output() {
    let (high, low, close) = high_low_close_series();
    let options = [14.0];
    let batch = Di.run(&[&high, &low, &close], &options).expect("di batch");
    let expected_plus = &batch[0];
    let expected_minus = &batch[1];

    let inputs: Vec<(Real, Real, Real)> = high
        .iter()
        .copied()
        .zip(low.iter().copied())
        .zip(close.iter().copied())
        .map(|((high, low), close)| (high, low, close))
        .collect();
    let mut state = Di::state(&options, expected_plus.len()).expect("di state");
    let produced = state.seed(&inputs).expect("di seed");
    assert_eq!(produced, expected_plus.len());
    assert_eq!(state.len(), expected_plus.len());
    assert_option_pair_eq(
        state.latest(),
        Some((
            *expected_plus.last().expect("plus di latest"),
            *expected_minus.last().expect("minus di latest"),
        )),
    );

    for index in 0..expected_plus.len() {
        assert_option_pair_eq(
            state.get(index),
            Some((
                expected_plus[expected_plus.len() - 1 - index],
                expected_minus[expected_minus.len() - 1 - index],
            )),
        );
    }
}

#[test]
fn adx_state_seed_and_indexed_history_match_batch_output() {
    let (high, low) = high_low_series();
    let options = [14.0];
    let expected = Adx.run_single(&[&high, &low], &options).expect("adx batch");

    let inputs: Vec<(Real, Real)> = high.iter().copied().zip(low.iter().copied()).collect();
    let mut state = Adx::state(&options, expected.len()).expect("adx state");
    let produced = state.seed(&inputs).expect("adx seed");
    assert_eq!(produced, expected.len());
    assert_eq!(state.len(), expected.len());
    assert_option_real_eq(state.latest(), expected.last().copied());

    for index in 0..expected.len() {
        assert_option_real_eq(state.get(index), Some(expected[expected.len() - 1 - index]));
    }
}

#[test]
fn adxr_state_seed_and_indexed_history_match_batch_output() {
    let (high, low) = high_low_series();
    let options = [14.0];
    let expected = Adxr
        .run_single(&[&high, &low], &options)
        .expect("adxr batch");

    let inputs: Vec<(Real, Real)> = high.iter().copied().zip(low.iter().copied()).collect();
    let mut state = Adxr::state(&options, expected.len()).expect("adxr state");
    let produced = state.seed(&inputs).expect("adxr seed");
    assert_eq!(produced, expected.len());
    assert_eq!(state.len(), expected.len());
    assert_option_real_eq(state.latest(), expected.last().copied());

    for index in 0..expected.len() {
        assert_option_real_eq(state.get(index), Some(expected[expected.len() - 1 - index]));
    }
}
