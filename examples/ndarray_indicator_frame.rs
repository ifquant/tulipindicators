use ndarray::array;
use tulipindicators::{run_aligned_ndarray_by_name, IndicatorError};

fn main() -> Result<(), IndicatorError> {
    let closes = array![100.0, 101.0, 102.0, 101.5, 103.0, 104.0];
    let frame = run_aligned_ndarray_by_name("sma", &[closes.view()], &[3.0])?;
    let sma = frame.column("sma").expect("sma output column");

    for (row_index, (value, valid)) in sma.values.iter().zip(&sma.valid).enumerate() {
        println!("row={row_index} valid={valid} sma={value}");
    }

    Ok(())
}
