//! Strict OHLCV ingestion. Timestamps are candle-open UTC milliseconds.
use std::{fs, path::Path};

#[derive(Clone, Copy, Debug)]
pub struct Candle {
    pub time: u64,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: f64,
}

pub fn read_csv(path: impl AsRef<Path>) -> Result<Vec<Candle>, String> {
    let input = fs::read_to_string(path).map_err(|e| e.to_string())?;
    parse_csv(&input)
}

pub fn parse_csv(input: &str) -> Result<Vec<Candle>, String> {
    let mut rows: Vec<Candle> = Vec::new();
    let mut lines = input.lines();
    let header = lines.next().ok_or("Empty CSV")?.trim_start_matches('\u{feff}').trim();
    if header != "open_time,open,high,low,close,volume" {
        return Err("Expected header: open_time,open,high,low,close,volume".into());
    }
    for (i, line) in lines.enumerate() {
        if line.trim().is_empty() { continue; }
        let f: Vec<&str> = line.split(',').map(str::trim).collect();
        if f.len() != 6 { return Err(format!("Invalid columns at line {}", i + 2)); }
        let num = |j: usize| f[j].parse::<f64>().map_err(|_| format!("Invalid number at line {}", i + 2));
        let c = Candle {
            time: f[0].parse().map_err(|_| format!("Invalid time at line {}", i + 2))?,
            open: num(1)?, high: num(2)?, low: num(3)?, close: num(4)?, volume: num(5)?,
        };
        if ![c.open,c.high,c.low,c.close,c.volume].iter().all(|x| x.is_finite())
            || c.low <= 0.0 || c.high < c.open.max(c.close)
            || c.low > c.open.min(c.close) || c.volume < 0.0 {
            return Err(format!("Invalid OHLCV at line {}", i + 2));
        }
        if let Some(prev) = rows.last() {
            if c.time <= prev.time { return Err("Timestamps must be strictly increasing".into()); }
        }
        rows.push(c);
    }
    validate_spacing(&rows)?;
    Ok(rows)
}

pub fn validate_spacing(rows: &[Candle]) -> Result<(), String> {
    if rows.len() < 2 { return Err("Need at least two candles".into()); }
    let interval = rows[1].time.checked_sub(rows[0].time).ok_or("Invalid time order")?;
    if interval == 0 || rows.windows(2).any(|w| w[1].time.checked_sub(w[0].time) != Some(interval)) {
        return Err("Irregular or missing candles. Repair dataset before testing.".into());
    }
    Ok(())
}

/// Deterministic fictional dataset, not historical market data.
pub fn synthetic(count: usize) -> Vec<Candle> {
    let mut last = 100.0;
    let mut rng = 27_u64;
    (0..count).map(|i| {
        rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1);
        let noise = ((rng >> 33) as f64 / 2147483648.0 - 0.5) * 0.008;
        let open = last;
        let close = open * (1.0 + 0.002 * (i as f64 / 19.0).sin() + noise);
        last = close;
        Candle { time: i as u64 * 900_000, open, high: open.max(close) * 1.002,
            low: open.min(close) * 0.998, close, volume: 100.0 + 5000.0 * noise.abs() }
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_invalid_and_unordered_data() {
        assert!(parse_csv("open_time,open,high,low,close,volume\n1,10,12,9,11,2\n1,10,12,9,11,2").is_err());
        assert!(parse_csv("open_time,open,high,low,close,volume\n1,10,9,8,11,2\n2,10,12,9,11,2").is_err());
    }
    #[test]
    fn rejects_gaps() {
        let csv = "open_time,open,high,low,close,volume\n1,10,12,9,11,2\n2,10,12,9,11,2\n4,10,12,9,11,2";
        assert!(parse_csv(csv).is_err());
    }
}
