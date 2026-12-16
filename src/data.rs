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
    pub flow: Option<(f64,u64)>,
}

pub fn read_csv(path: impl AsRef<Path>) -> Result<Vec<Candle>, String> {
    let input = fs::read_to_string(path).map_err(|e| e.to_string())?;
    parse_csv(&input)
}

pub fn parse_csv(input: &str) -> Result<Vec<Candle>, String> {
    let input=input.trim_start_matches('\u{feff}').trim();
    if input.lines().next().is_some_and(|line|line.split(',').count()==12){
        let mut normalized=String::from("open_time,open,high,low,close,volume\n");
        let mut duration=None;
        for (i,line) in input.lines().enumerate(){
            let f:Vec<_>=line.split(',').map(str::trim).collect();
            if f.len()!=12 || f.iter().any(|v| !v.parse::<f64>().is_ok_and(|n|n.is_finite()&&n>=0.0)){
                return Err(format!("Linha Binance inválida: {}",i+1));
            }
            let t:u64=f[0].parse().map_err(|_|"Horário inválido")?;
            let end:u64=f[6].parse().map_err(|_|"Fechamento inválido")?;
            let unit=if t>=100_000_000_000_000 {1000}else{1};
            let next=end.checked_add(1).ok_or("Fechamento inválido")?;
            if next<=t || t%unit!=0 || next%unit!=0 {return Err("Duração inválida".into());}
            let step=(next-t)/unit;
            if duration.replace(step).is_some_and(|d|d!=step){return Err("Intervalos inconsistentes".into());}
            normalized.push_str(&format!("{},{}\n",t/unit,f[1..6].join(",")));
        }
        let mut rows=parse_csv(&normalized)?;
        for (c,line) in rows.iter_mut().zip(input.lines()){
            let values:Vec<_>=line.split(',').map(str::trim).collect();
            let buy:f64=values[9].parse().map_err(|_|"Volume inválido")?;
            let count:u64=values[8].parse().map_err(|_|"Contagem inválida")?;
            if buy>c.volume {return Err("Volume comprador acima do total".into());}
            c.flow=Some((buy,count));
        }
        if duration!=Some(rows[1].time-rows[0].time){return Err("Lacuna no arquivo Binance".into());}
        return Ok(rows);
    }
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
            open: num(1)?, high: num(2)?, low: num(3)?, close: num(4)?, volume: num(5)?, flow:None,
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
            low: open.min(close) * 0.998, close, volume: 100.0 + 5000.0 * noise.abs(),flow:None }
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

#[test]
fn native_spot_csv(){
 let input="1735689600000000,10,12,9,11,50,1735690499999999,500,1,2,20,0\n1735690500000000,11,12,9,10,60,1735691399999999,600,1,2,20,0";
 let r=parse_csv(input).unwrap();
 assert_eq!(r[0].time,1735689600000);
 assert_eq!(r[1].time-r[0].time,900000);
 assert!(parse_csv(&input.replace("1735691399999999","1735691399999000")).is_err());
}

pub fn merge(input:&str)->Result<Vec<Candle>,String>{
    let mut sets=input.split("\n---RVFILE---\n").map(parse_csv).collect::<Result<Vec<_>,_>>()?;
    sets.sort_by_key(|s|s[0].time);
    let all:Vec<_>=sets.into_iter().flatten().collect();
    validate_spacing(&all)?;
    if all.iter().any(|c|c.flow.is_some()!=all[0].flow.is_some()){
        return Err("Use o mesmo formato em todos os meses".into());
    }
    Ok(all)
}

#[test]
fn consecutive_only(){
    let a="open_time,open,high,low,close,volume\n0,1,1,1,1,0\n1,1,1,1,1,0";
    let b=a.replace("\n1,","\n3,").replace("\n0,","\n2,");
    assert_eq!(merge(&format!("{b}\n---RVFILE---\n{a}")).unwrap().len(),4);
    assert!(merge(&format!("{a}\n---RVFILE---\n{a}")).is_err());
}
