//! Public Spot cache. One fully validated UTC day per file.
//! The checksum detects accidental corruption, not malicious edits.
use crate::{data::Candle, market};
use std::{
    env, fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

const DAY: u64 = 86_400_000;
const RECORD: usize = 8 * 8;
static NEXT: AtomicU64 = AtomicU64::new(0);

pub fn root() -> Result<PathBuf, String> {
    let var = |name: &str| env::var_os(name).filter(|s| !s.is_empty()).map(PathBuf::from);
    if let Some(dir) = var("RV_QUANT_HOME") {
        return Ok(dir);
    }
    let base = var("LOCALAPPDATA")
        .or_else(|| var("HOME").map(|dir| dir.join(".local").join("share")))
        .ok_or("Diretório de dados locais indisponível")?;
    Ok(base.join("RV-QuantTrade"))
}

fn checksum(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf29ce484222325, |hash, &b| {
        (hash ^ u64::from(b)).wrapping_mul(0x100000001b3)
    })
}

fn valid(rows: &[Candle], start: u64, step: u64, count: usize) -> bool {
    rows.len() == count && rows.iter().enumerate().all(|(k, b)| {
        b.time == start + k as u64 * step
            && [b.open, b.high, b.low, b.close, b.volume].iter().all(|x| x.is_finite())
            && b.low > 0.0 && b.low <= b.open.min(b.close)
            && b.high >= b.open.max(b.close) && b.volume >= 0.0
            && b.flow.is_some_and(|(buy, _)| buy >= 0.0 && buy <= b.volume)
    })
}

fn read_day(path: &Path, header: &[u8], start: u64, step: u64) -> Option<Vec<Candle>> {
    let n = (DAY / step) as usize;
    let size = header.len() + RECORD * n + 8;
    let file = fs::File::open(path).ok()?;
    let mut buf = Vec::with_capacity(size);
    file.take(size as u64 + 1).read_to_end(&mut buf).ok()?;
    if buf.len() != size || !buf.starts_with(header) { return None; }
    let (data, sum) = buf.split_at(size - 8);
    if sum != checksum(data).to_le_bytes() { return None; }
    let mut rows = Vec::with_capacity(n);
    for bytes in data[header.len()..].chunks_exact(RECORD) {
        let mut words = bytes.chunks_exact(8).map(|w| u64::from_le_bytes(w.try_into().unwrap()));
        let mut word = || words.next().unwrap();
        rows.push(Candle {
            time: word(), open: f64::from_bits(word()), high: f64::from_bits(word()),
            low: f64::from_bits(word()), close: f64::from_bits(word()),
            volume: f64::from_bits(word()), flow: Some((f64::from_bits(word()), word())),
        });
    }
    valid(&rows, start, step, n).then_some(rows)
}

fn write_day(path: &Path, header: &[u8], rows: &[Candle]) -> std::io::Result<()> {
    let mut buf = header.to_vec();
    for b in rows {
        let (buy, count) = b.flow.expect("validated flow");
        for x in [b.time, b.open.to_bits(), b.high.to_bits(), b.low.to_bits(),
                  b.close.to_bits(), b.volume.to_bits(), buy.to_bits(), count] {
            buf.extend_from_slice(&x.to_le_bytes());
        }
    }
    let sum = checksum(&buf);
    buf.extend_from_slice(&sum.to_le_bytes());
    let temp = path.with_extension(format!("{}.{}.tmp", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let mut file = fs::File::create_new(&temp)?;
    let result = file.write_all(&buf).and_then(|_| file.sync_all());
    drop(file);
    let result = result.and_then(|_| fs::rename(&temp, path));
    if result.is_err() { let _ = fs::remove_file(temp); }
    result
}

/// Exclusive end in UTC milliseconds. Counts only newly populated candles,
/// never extra overlap fetched for the upstream 600-candle minimum.
pub fn load(symbol: &str, interval: &str, start: u64, end: u64, offline: bool)
    -> Result<(Vec<Candle>, usize), String>
{
    load_from(&root()?, symbol, interval, start, end, offline, market::download)
}

fn load_from(
    base: &Path, symbol: &str, interval: &str, start: u64, end: u64, offline: bool,
    mut fetch: impl FnMut(&str, &str, u64, u64) -> Result<Vec<Candle>, String>,
) -> Result<(Vec<Candle>, usize), String> {
    if !(5..=20).contains(&symbol.len())
        || !symbol.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit()) {
        return Err("Par Spot inválido".into());
    }
    if !matches!(interval, "1m" | "5m" | "15m") {
        return Err("Histórico local usa 1, 5 ou 15 minutos".into());
    }
    let step = market::interval_ms(interval)?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH)
        .map_err(|_| "Relógio inválido")?.as_millis() as u64;
    if start >= end || start % DAY != 0 || end % DAY != 0 || end >= now.saturating_sub(5000) {
        return Err("Use dias UTC completos já encerrados, com fim exclusivo".into());
    }
    let total = (end - start) / step;
    if !(600..=350_000).contains(&total) {
        return Err("Use entre 600 e 350.000 velas no histórico".into());
    }
    let dir = base.join("history").join(symbol).join(interval);
    let per_day = (DAY / step) as usize;
    let len = total as usize / per_day;
    let date = |k: usize| start + DAY * k as u64;
    let path = |k| dir.join(format!("{}.rvd", date(k)));
    let header = |k| format!("RV1 {symbol} {interval} {}\n", date(k));
    let mut days: Vec<_> = (0..len).map(|k| {
        read_day(&path(k), header(k).as_bytes(), date(k), step)
    }).collect();
    let mut added = 0;
    let mut i = 0;
    while i < len {
        if days[i].is_some() { i += 1; continue; }
        if offline {
            return Err(format!("Histórico local ausente ou inválido em {} UTC (ms). Sincronize online.", date(i)));
        }
        let first = i;
        while i < len && days[i].is_none() && i-first < 15_000 / per_day { i += 1; }
        // Pad short gaps inside the user's selected range. Only persist the gap.
        let batch = (i-first).max(600usize.div_ceil(per_day));
        let left = first.min(len - batch);
        let rows = fetch(symbol, interval, date(left), date(left + batch))?;
        if !valid(&rows, date(left), step, batch * per_day) {
            return Err("Histórico baixado incompleto, irregular ou sem fluxo válido".into());
        }
        fs::create_dir_all(&dir).map_err(|e| format!("Erro ao criar histórico local: {e}"))?;
        for k in first..i {
            let offset = (k-left) * per_day;
            let day = &rows[offset..offset+per_day];
            write_day(&path(k), header(k).as_bytes(), day)
                .map_err(|e| format!("Erro ao gravar histórico local: {e}"))?;
            days[k] = Some(day.to_vec());
            added += per_day;
        }
    }
    let rows: Vec<_> = days.into_iter().flatten().flatten().collect();
    if !valid(&rows, start, step, total as usize) {
        return Err("Histórico local descontínuo".into());
    }
    Ok((rows, added))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp() -> PathBuf {
        env::temp_dir().join(format!("rv-history-{}-{}-{}", std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed)))
    }

    fn fake(_: &str, interval: &str, start: u64, end: u64) -> Result<Vec<Candle>, String> {
        let step = market::interval_ms(interval)?;
        assert!((600..=15_000).contains(&((end - start) / step)));
        Ok((start..end).step_by(step as usize).map(|time| Candle {
            time, open: 10.0, high: 11.0, low: 9.0, close: 10.5,
            volume: 7.0, flow: Some((3.25, 9)),
        }).collect())
    }

    fn never(_: &str, _: &str, _: u64, _: u64) -> Result<Vec<Candle>, String> {
        panic!("network forbidden")
    }

    #[test]
    fn incremental_offline_and_corruption_repair() {
        let p = temp();
        let load_days = |n: u64, offline, fetch: fn(&str, &str, u64, u64) -> Result<Vec<Candle>, String>| {
            load_from(&p, "BTCUSDT", "15m", 0, n * DAY, offline, fetch)
        };
        assert!(load_days(7, true, never).is_err());
        assert_eq!(load_days(7, false, fake).unwrap().1, 672);
        assert_eq!(load_days(8, false, fake).unwrap().1, 96);
        assert_eq!(load_days(8, false, never).unwrap().1, 0);
        let (rows, added) = load_days(8, true, never).unwrap();
        assert_eq!(added, 0);
        assert_eq!(rows.len(), 768);
        assert_eq!(rows[767].flow, Some((3.25, 9)));
        assert_eq!(rows[767].time, 8*DAY - 900_000);
        let file = p.join("history/BTCUSDT/15m/0.rvd");
        let mut buf = fs::read(&file).unwrap();
        buf[100] ^= 1;
        fs::write(&file, buf).unwrap();
        assert!(load_days(8, true, never).is_err());
        assert_eq!(load_days(8, false, fake).unwrap().1, 96);
        let other = p.join("history/ETHUSDT/15m");
        fs::create_dir_all(&other).unwrap();
        fs::copy(&file, other.join("0.rvd")).unwrap();
        assert_eq!(load_from(&p, "ETHUSDT", "15m", 0, 7*DAY, false, fake).unwrap().1, 672);
        fs::remove_dir_all(p).unwrap();
    }

    #[test]
    fn splits_large_requests_and_recovers_from_interruption() {
        let p = temp();
        let mut calls = 0;
        let result = load_from(&p, "BTCUSDT", "1m", 0, 11*DAY, false, |s, i, a, b| {
            calls += 1;
            let mut rows = fake(s, i, a, b)?;
            if calls == 2 { rows[1].time = a; }
            Ok(rows)
        });
        assert!(result.is_err());
        assert_eq!(calls, 2);
        let (rows, added) = load_from(&p, "BTCUSDT", "1m", 0, 11*DAY, false, fake).unwrap();
        assert_eq!(added, 1440);
        assert_eq!(rows.len(), 15840);
        fs::remove_dir_all(p).unwrap();
    }

    #[test]
    fn invalid_ranges_and_paths_never_call_market() {
        let p = temp();
        for (s, interval, a, b) in [
            ("../BTC", "5m", 0, 4*DAY), ("BTCUSDT", "../", 0, 4*DAY),
            ("BTCUSDT", "1m", 0, 244*DAY), ("BTCUSDT", "5m", 0, DAY),
            ("BTCUSDT", "5m", 1, 4*DAY), ("BTCUSDT", "5m", DAY, 0),
            ("BTCUSDT", "5m", 0, u64::MAX / DAY * DAY),
        ] {
            assert!(load_from(&p, s, interval, a, b, false, never).is_err());
        }
        assert!(!p.exists());
    }
}
