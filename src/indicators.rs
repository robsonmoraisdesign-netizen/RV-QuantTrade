//! Features available at the close of candle i; no future candles accessed.
use crate::data::Candle;

pub const WARMUP: usize = 30;
pub const N_FEATURES: usize = 7;
pub type Features = [f64; N_FEATURES];

pub fn features(rows: &[Candle], i: usize) -> Option<Features> {
    if i < WARMUP || i >= rows.len() { return None; }
    let c = rows[i];
    let window = &rows[i - 19..=i];
    let mean = window.iter().map(|x| x.close).sum::<f64>() / 20.0;
    let vol_mean = window.iter().map(|x| x.volume).sum::<f64>() / 20.0;
    let variance = window.iter().map(|x| (x.close / mean - 1.0).powi(2)).sum::<f64>() / 20.0;
    let mut gains = 0.0;
    let mut losses = 0.0;
    let mut atr = 0.0;
    for j in i - 13..=i {
        let delta = rows[j].close - rows[j - 1].close;
        gains += delta.max(0.0);
        losses += (-delta).max(0.0);
        atr += (rows[j].high - rows[j].low)
            .max((rows[j].high - rows[j - 1].close).abs())
            .max((rows[j].low - rows[j - 1].close).abs());
    }
    let rsi = if gains + losses > 0.0 { gains / (gains + losses) } else { 0.5 };
    let ema = |period: usize| {
        let a = 2.0 / (period as f64 + 1.0);
        rows[i - 29..=i].iter().skip(1)
            .fold(rows[i - 29].close, |prev, x| a * x.close + (1.0 - a) * prev)
    };
    Some([
        c.close / rows[i - 1].close - 1.0,
        c.close / rows[i - 5].close - 1.0,
        ema(8) / ema(21) - 1.0,
        rsi - 0.5,
        variance.sqrt(),
        atr / 14.0 / c.close,
        if vol_mean > 0.0 { c.volume / vol_mean - 1.0 } else { 0.0 },
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::synthetic;
    #[test]
    fn features_do_not_read_future() {
        let mut rows = synthetic(100);
        let before = features(&rows, 50).unwrap();
        rows[51].close *= 2.0;
        assert_eq!(before, features(&rows, 50).unwrap());
    }
}
