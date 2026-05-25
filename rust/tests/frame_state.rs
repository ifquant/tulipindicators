use tulipindicators::{DynamicIndicatorFrameState, IndicatorError, Real};

#[test]
fn emits_row_indexed_updates_through_warmup() -> Result<(), IndicatorError> {
    let mut state = DynamicIndicatorFrameState::from_name("sma", &[3.0], 8)?;

    let first = state.update(&[1.0])?;
    assert_eq!(first.row_index, 0);
    assert!(!first.valid);
    assert_eq!(first.values, vec![0.0]);

    let second = state.update(&[2.0])?;
    assert_eq!(second.row_index, 1);
    assert!(!second.valid);
    assert_eq!(second.values, vec![0.0]);

    let third = state.update(&[3.0])?;
    assert_eq!(third.row_index, 2);
    assert!(third.valid);
    assert_eq!(third.values, vec![2.0]);
    assert_eq!(state.latest_ref(), Some(&[2.0][..]));
    assert_eq!(state.row_count(), 3);

    Ok(())
}

#[test]
fn seeding_returns_batch_frame_and_continues_with_next_row_index() -> Result<(), IndicatorError> {
    let closes: Vec<Real> = vec![1.0, 2.0, 3.0, 4.0, 5.0];
    let mut state = DynamicIndicatorFrameState::from_name("sma", &[3.0], 8)?;
    let frame = state.seed_columns(&[&closes])?;

    assert_eq!(frame.input_len, closes.len());
    assert_eq!(
        frame.column("sma").expect("sma").values,
        vec![0.0, 0.0, 2.0, 3.0, 4.0]
    );
    assert_eq!(state.row_count(), closes.len());
    assert_eq!(state.latest_ref(), Some(&[4.0][..]));

    let update = state.update(&[6.0])?;
    assert_eq!(update.row_index, 5);
    assert_eq!(update.values, vec![5.0]);
    assert!(update.valid);

    Ok(())
}

#[test]
fn reset_clears_alignment_and_dynamic_history() -> Result<(), IndicatorError> {
    let mut state = DynamicIndicatorFrameState::from_name("sma", &[2.0], 4)?;
    state.update(&[10.0])?;
    state.update(&[12.0])?;
    assert_eq!(state.row_count(), 2);
    assert!(!state.is_empty());

    state.reset()?;
    assert_eq!(state.row_count(), 0);
    assert!(state.is_empty());
    assert_eq!(state.update(&[20.0])?.row_index, 0);

    Ok(())
}

#[test]
fn rejects_unknown_registry_name() {
    let error = match DynamicIndicatorFrameState::from_name("not_real", &[3.0], 8) {
        Ok(_) => panic!("unknown indicator should fail"),
        Err(error) => error,
    };
    assert_eq!(
        error,
        IndicatorError::UnknownIndicator {
            name: "not_real".to_string()
        }
    );
}
