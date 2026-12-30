//! Local-only dashboard, no dependencies, no authenticated endpoints.
use crate::{backtest::Config,data::{merge,synthetic},market,research};
use std::{io::{BufRead,BufReader,Read,Write},net::{TcpListener,TcpStream},process::Command,time::Duration};
const HTML:&str=include_str!("dashboard.html");

fn param<'a>(query:&'a str,key:&str)->Option<&'a str>{query.split('&').filter_map(|p|p.split_once('=')).find(|(k,_)|*k==key).map(|(_,v)|v)}
fn number<T:std::str::FromStr>(query:&str,key:&str)->Result<T,String>{param(query,key).ok_or_else(||format!("Missing {key}"))?.parse().map_err(|_|format!("Invalid {key}"))}
fn config(q:&str)->Result<Config,String>{
    let d=Config::default();
    let get=|k:&str,v:f64|->Result<f64,String>{if param(q,k).is_some(){number(q,k)}else{Ok(v)}};
    let c=Config{capital:get("capital",d.capital)?,fraction:get("fraction",d.fraction)?,fee:get("fee",d.fee)?,slippage:get("slippage",d.slippage)?,min_order:get("min_order",d.min_order)?,max_drawdown:get("drawdown",d.max_drawdown)?,..d};c.validate()?;Ok(c)
}
fn json_string(s:&str)->String{
    let mut t=String::from("\"");
    for c in s.chars(){match c{'"'=>t.push_str("\\\""),'\\'=>t.push_str("\\\\"),'\n'=>t.push_str("\\n"),'\r'=>t.push_str("\\r"),'\t'=>t.push_str("\\t"), c if c.is_control()=>t.push_str(&format!("\\u{:04x}",c as u32)),c=>t.push(c)}}
    t.push('"');t
}
fn respond(stream:&mut TcpStream,status:&str,kind:&str,body:&str)->std::io::Result<()> {
    write!(stream,"HTTP/1.1 {status}\r\nContent-Type: {kind}; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\n\r\n",body.len())?;
    stream.write_all(body.as_bytes())
}
fn daily_api(path:&str,q:&str,body:&[u8],cfg:Config)->Result<String,String>{
    use std::fs;
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash,Hasher};
    let pair=param(q,"symbol").ok_or("Par ausente")?;
    let interval=param(q,"interval").ok_or("Intervalo ausente")?;
    if !matches!(pair,"BTCUSDT"|"ETHUSDT"|"SOLUSDT"|"BNBUSDT"|"XRPUSDT"|"DOGEUSDT") ||
       !matches!(interval,"1m"|"5m"|"15m"){return Err("Par ou intervalo inválido".into());}
    let root=crate::history::root()?.join("reports").join("0.9.4").join(pair).join(interval);
    if path=="/api/last"{
        let previous=crate::history::root()?.join("reports").join("0.9.1").join(pair).join(interval);
        let second=crate::history::root()?.join("reports").join("0.9.2").join(pair).join(interval);
        let third=crate::history::root()?.join("reports").join("0.9.3").join(pair).join(interval);
        let latest=[&root,&previous,&second,&third].into_iter().filter_map(|dir|fs::read_dir(dir).ok()).flatten().flatten()
            .map(|e|e.path()).filter(|p|p.extension().is_some_and(|e|e=="json"))
            .max_by_key(|p|p.metadata().and_then(|m|m.modified()).ok())
            .ok_or("Nenhum treino salvo para este par e intervalo.")?;
        return fs::read_to_string(latest).map_err(|e|e.to_string());
    }
    let days:usize=number(q,"days")?;
    if !(1..=365).contains(&days){return Err("Use de 1 a 365 dias de teste".into());}
    let (rows,new,source)=if path=="/api/daily-csv" {
        let r=merge(std::str::from_utf8(body).map_err(|_|"CSV deve ser UTF-8")?)?;
        if r.len()>350000 || r[1].time-r[0].time!=market::interval_ms(interval)?{return Err("Intervalo incorreto ou mais de 350 mil velas".into());}
        (r,0,"csv")
    } else {
        let start:u64=number(q,"start")?;
        let end:u64=number(q,"end")?;
        if end.saturating_sub(start)<(days as u64+1)*86400000 {return Err("Inclua pelo menos um dia anterior ao teste".into());}
        let (r,n)=crate::history::load(pair,interval,start,end,param(q,"offline")==Some("1"))?;
        (r,n,"binance")
    };
    let report=crate::daily::run(&rows,cfg,days)?;
    let end=rows.last().unwrap().time+market::interval_ms(interval)?;
    let data=format!(r#"{{"pair":"{pair}","interval":"{interval}","source":"{source}","start":{},"end_exclusive":{end},"candles":{},"new_candles":{new},"config":{{"capital":{},"fraction":{},"fee":{},"slippage":{},"min_order":{},"drawdown":{}}},"report":{report}}}"#,rows[0].time,rows.len(),cfg.capital,cfg.fraction,cfg.fee,cfg.slippage,cfg.min_order,cfg.max_drawdown);
    fs::create_dir_all(&root).map_err(|e|format!("Erro ao salvar histórico: {e}"))?;
    let mut hasher=DefaultHasher::new();
    data.hash(&mut hasher);
    let dest=root.join(format!("{}-{:016x}.json",end,hasher.finish()));
    let temp=dest.with_extension(format!("{}.tmp",std::process::id()));
    fs::write(&temp,&data).map_err(|e|e.to_string())?;
    if dest.exists(){fs::remove_file(&dest).map_err(|e|e.to_string())?;}
    fs::rename(temp,dest).map_err(|e|e.to_string())?;
    Ok(data)
}

fn handle(stream:&mut TcpStream,port:u16)->Result<(),String>{
    stream.set_read_timeout(Some(Duration::from_secs(15))).map_err(|e|e.to_string())?;
    stream.set_write_timeout(Some(Duration::from_secs(15))).map_err(|e|e.to_string())?;
    let mut buf=BufReader::new(stream);
    let mut request=String::new();
    buf.by_ref().take(8193).read_line(&mut request).map_err(|e|e.to_string())?;
    if request.len()>8192{return Err("Request too large".into());}
    let mut parts=request.split_whitespace();
    let method=parts.next().ok_or("Missing HTTP method")?;
    let target=parts.next().ok_or("Missing HTTP path")?;
    let (path,q)=target.split_once('?').unwrap_or((target,""));
    let mut length=0_usize; let mut host=String::new();let mut origin=None;
    let mut total=request.len();
    loop {
        let mut line=String::new();let n=buf.by_ref().take(8193).read_line(&mut line).map_err(|e|e.to_string())?;
        total+=n;if total>16384||n==0{return Err("Invalid HTTP headers".into());}
        if line=="\r\n"||line=="\n"{break;}
        if let Some((name,val))=line.split_once(':'){match name.to_ascii_lowercase().as_str(){
            "content-length"=>length=val.trim().parse().map_err(|_|"Invalid length")?,
            "host"=>host=val.trim().to_string(), "origin"=>origin=Some(val.trim().to_string()),
            "transfer-encoding"=>return Err("Transfer encoding unsupported".into()),_=>{}
        }}
    }
    let allowed=format!("127.0.0.1:{port}");
    if host!=allowed || origin.as_ref().is_some_and(|v|v!=&format!("http://{allowed}")) {return Err("Only local dashboard requests allowed".into());}
    if length>64_000_000{return Err("CSV is too large".into());}
    let mut body=vec![0;length];buf.read_exact(&mut body).map_err(|e|e.to_string())?;
    let stream=buf.into_inner();
    if method=="GET"&&path=="/"{respond(stream,"200 OK","text/html",HTML).map_err(|e|e.to_string())?;return Ok(());}
    if method=="GET"&&path=="/replay.js"{respond(stream,"200 OK","text/javascript",include_str!("replay.js")).map_err(|e|e.to_string())?;return Ok(());}
    if method!="POST"{respond(stream,"404 Not Found","text/plain","Not found").map_err(|e|e.to_string())?;return Ok(());}
    let result=(||->Result<String,String>{
        let cfg=config(q)?;
        if matches!(path,"/api/daily"|"/api/daily-csv"|"/api/last"){return daily_api(path,q,&body,cfg);}
        let rows=match path{
            "/api/demo"=>synthetic(1500),
            "/api/csv"=>merge(std::str::from_utf8(&body).map_err(|_|"CSV must be UTF-8")?)?,
            "/api/binance"=>market::download(param(q,"symbol").ok_or("Missing symbol")?,param(q,"interval").ok_or("Missing interval")?,number(q,"start")?,number(q,"end")?)?,
            _=>return Err("Unknown endpoint".into())
        };
        if param(q,"mode")==Some("dynamic"){let days=param(q,"days").map(|_|number::<usize>(q,"days")).transpose()?;return crate::dynamic::run_window(&rows,cfg,days);}
        let report=research::grouped(&rows,cfg,if param(q,"group").is_some(){number(q,"group")?}else{1})?;
        Ok(report.json())
    })();
    match result{Ok(s)=>respond(stream,"200 OK","application/json",&s),Err(e)=>respond(stream,"400 Bad Request","application/json",&format!("{{\"error\":{}}}",json_string(&e)))}.map_err(|e|e.to_string())
}
pub fn serve(open:bool)->Result<(),String>{
    let listener=TcpListener::bind(("127.0.0.1",0)).map_err(|e|e.to_string())?;
    let port=listener.local_addr().map_err(|e|e.to_string())?.port();
    let url=format!("http://127.0.0.1:{port}/");
    println!("RV-QuantTrade 0.9.4 - dashboard local\n{url}\nPress Ctrl+C to stop. No real trades.");
    if open {
        let mut cmd=if cfg!(windows){let mut c=Command::new("cmd");c.args(["/C","start","",&url]);c}else if cfg!(target_os="macos"){let mut c=Command::new("open");c.arg(&url);c}else{let mut c=Command::new("xdg-open");c.arg(&url);c};
        if let Err(e)=cmd.spawn(){eprintln!("Open the URL manually: {e}");}
    }
    for stream in listener.incoming(){match stream {Ok(mut s)=>{if let Err(e)=handle(&mut s,port){let _=respond(&mut s,"400 Bad Request","application/json",&format!("{{\"error\":{}}}",json_string(&e)));}},Err(e)=>eprintln!("Connection error: {e}")}}
    Ok(())
}
#[cfg(test)]
mod tests{use super::*;#[test]fn escapes_error(){assert_eq!(json_string("a\"b\n"),"\"a\\\"b\\n\"");}#[test]fn rejects_invalid_fraction(){assert!(config("fraction=2").is_err());}}
