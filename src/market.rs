//! Read-only public Spot market data. Uses OS curl for HTTPS without embedding credentials.
use crate::{data::{parse_csv,Candle},research::MAX_CANDLES};
use std::{process::Command,time::{SystemTime,UNIX_EPOCH,Duration},thread};

pub const HEADER:&str="open_time,open,high,low,close,volume\n";
pub fn interval_ms(interval:&str)->Result<u64,String>{
    match interval{"1m"=>Ok(60000),"5m"=>Ok(300000),"15m"=>Ok(900000),"30m"=>Ok(1800000),"1h"=>Ok(3600000),"4h"=>Ok(14400000),"1d"=>Ok(86400000),_=>Err("Unsupported interval".into())}
}
fn parse_page(input:&str)->Result<Vec<(u64,String,u64)>,String>{
    // This is a strict parser for the documented kline array (scalar numbers and numeric strings).
    // No general JSON values, escape sequences, or error objects are accepted.
    let s=input.trim();
    let inner=s.strip_prefix('[').and_then(|v|v.strip_suffix(']')).ok_or("Unexpected Binance response")?.trim();
    if inner.is_empty(){return Ok(Vec::new());}
    let mut cursor=inner;let mut rows=Vec::new();
    loop {
        cursor=cursor.trim_start();
        let tail=cursor.strip_prefix('[').ok_or("Invalid kline array")?;
        let close=tail.find(']').ok_or("Unterminated kline")?;
        let f:Vec<&str>=tail[..close].split(',').map(|x|x.trim().trim_matches('"')).collect();
        if f.len()!=12{return Err("Invalid kline column count".into());}
        for x in &f {if !x.parse::<f64>().is_ok_and(|n|n.is_finite()){return Err("Invalid kline value".into());}}
        let open:u64=f[0].parse().map_err(|_|"Invalid opening timestamp")?;
        let closing:u64=f[6].parse().map_err(|_|"Invalid closing timestamp")?;
        rows.push((open,f.join(","),closing));
        cursor=tail[close+1..].trim_start();
        if cursor.is_empty(){break;}
        cursor=cursor.strip_prefix(',').ok_or("Invalid kline separator")?;
    }
    Ok(rows)
}

pub fn download(symbol:&str,interval:&str,start:u64,end:u64)->Result<Vec<Candle>,String>{
    if !(5..=20).contains(&symbol.len())||!symbol.bytes().all(|c|c.is_ascii_uppercase()||c.is_ascii_digit()){return Err("Invalid symbol (uppercase letters and numbers only)".into());}
    let step=interval_ms(interval)?;
    let now=SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_|"Invalid clock")?.as_millis() as u64;
    if end>=now.saturating_sub(5_000)||start>=end||start%step!=0||end%step!=0{return Err("Choose a past UTC-aligned range".into());}
    let count=(end-start)/step;
    if count<600||count>MAX_CANDLES as u64{return Err(format!("Range must contain 600 to {MAX_CANDLES} candles"));}
    let mut csv=String::new();let mut cursor=start;
    while cursor<end{
        let url=format!("https://data-api.binance.vision/api/v3/klines?symbol={symbol}&interval={interval}&startTime={cursor}&endTime={}&limit=1000",end-1);
        let exe=if cfg!(windows){"curl.exe"}else{"curl"};
        let result=Command::new(exe).args(["--disable","--fail","--silent","--show-error","--connect-timeout","10","--max-time","30","--proto","=https",&url]).output().map_err(|e|format!("Cannot start curl: {e}. Install curl or import a CSV."))?;
        if !result.status.success(){return Err(format!("Binance data request failed (curl {}): {}",result.status,String::from_utf8_lossy(&result.stderr).trim()));}
        let body=String::from_utf8(result.stdout).map_err(|_|"Invalid UTF-8 response")?;
        let page=parse_page(&body)?;
        if page.is_empty(){return Err("No candles returned for the requested range".into());}
        for (open,line,closing) in page{
            if open!=cursor||closing!=open+step-1||closing>=end{return Err("Missing, duplicate or incomplete Binance candle".into());}
            csv.push_str(&line);csv.push('\n');cursor+=step;
        }
        if cursor<end{thread::sleep(Duration::from_millis(300));}
    }
    let rows=parse_csv(&csv)?;
    if rows.len()!=count as usize{return Err("Incomplete data range".into());}
    Ok(rows)
}
pub fn csv(rows:&[Candle])->String{
    let mut s=String::from(HEADER);
    for c in rows{s.push_str(&format!("{},{},{},{},{},{}\n",c.time,c.open,c.high,c.low,c.close,c.volume));}
    s
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn parses_documented_array(){
        let s=r#"[[0,"100","102","99","101","3",59999,"300",2,"1","100","0"], [60000,"101","103","100","102","3",119999,"300",2,"1","100","0"]]"#;
        let page=parse_page(s).unwrap();assert_eq!(page.len(),2);assert_eq!(page[0].1,"0,100,102,99,101,3,59999,300,2,1,100,0");
        assert!(parse_page(r#"{"code":-1}"#).is_err());
    }
    #[test]fn fails_bad_ranges(){assert!(download("BAD&x","15m",0,900000).is_err());}
}
