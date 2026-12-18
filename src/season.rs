//! Per-symbol, fully invested only up to the configured fraction. Hourly candidate
//! labels overlap, but executed trades within any one account never overlap.
use crate::{backtest::Config, data::{Candle,validate_spacing}};

const HOUR:u64=3_600_000;
const SLOTS:usize=168;
fn slot(ms:u64)->usize {
    // Unix epoch Thursday 00 UTC = Wednesday 21 local. Monday is zero.
    ((ms/HOUR+69)%168) as usize
}

#[derive(Clone,Copy,Default)]
struct Cell { n:usize, net:f64, volume:f64, volatility:f64 }
impl Cell {
    fn add(&mut self,y:f64,volume:f64,volatility:f64) {
        self.n+=1;
        self.net+=y;
        self.volume+=volume;
        self.volatility+=volatility;
    }
    fn mean(&self)->f64 { self.net/self.n.max(1) as f64 }
    fn effect(&self,center:f64,min:usize,prior:f64)->f64 {
        if self.n<min {0.0} else {(self.net-center*self.n as f64)/(self.n as f64+prior)}
    }
}

#[derive(Clone,Copy)]
struct Hour { volume:f64, range:f64, up:bool }
fn summarize(x:&[Candle])->Hour {
    let high=x.iter().map(|v|v.high).fold(0.0,f64::max);
    let low=x.iter().map(|v|v.low).fold(x[0].open,f64::min);
    Hour{volume:x.iter().map(|v|v.volume).sum(),range:(high-low)/x[0].open,
        up:x.last().unwrap().close>=x[0].open}
}

// Strictly previous hours only. The reference four hours exclude the last hour.
fn state(x:&[Hour],i:usize)->usize {
    let prev=x[i-1];
    let earlier=&x[i-5..i-1];
    usize::from(prev.up)
        +2*usize::from(prev.volume*4.0>earlier.iter().map(|v|v.volume).sum::<f64>())
        +4*usize::from(prev.range*4.0>earlier.iter().map(|v|v.range).sum::<f64>())
}

struct History {
    all:Cell, groups:[Cell;8], hours:[Cell;24], days:[Cell;7], slots:[Cell;SLOTS],
}
impl History {
    fn observe(&mut self,group:Option<usize>,s:usize,x:Hour,y:f64) {
        self.all.add(y,0.0,0.0);
        if let Some(g)=group {self.groups[g].add(y,0.0,0.0);}
        self.hours[s%24].add(y,0.0,0.0);
        self.days[s/24].add(y,0.0,0.0);
        self.slots[s].add(y,x.volume,x.range);
    }
    fn predict(&self,g:usize,s:usize)->Option<(f64,f64)> {
        if self.groups[g].n<12 {return None;}
        let center=self.all.mean();
        let base=center+self.groups[g].effect(center,12,12.0);
        // Average marginal calendar deviations instead of adding correlated effects.
        let delta=(self.hours[s%24].effect(center,12,24.0)
            +self.days[s/24].effect(center,48,96.0)
            +self.slots[s].effect(center,3,8.0))/3.0;
        Some((base,base+delta))
    }
    fn profile(&self)->String {
        self.slots.iter().enumerate().map(|(s,a)|{
            let n=a.n.max(1) as f64;
            format!(r#"{{"day":{},"hour":{},"n":{},"volume":{},"volatility":{},"net":{}}}"#,
                s/24,s%24,a.n,a.volume/n,a.volatility/n,a.mean())
        }).collect::<Vec<_>>().join(",")
    }
}

#[derive(Clone,Copy)]
struct Exit { end:usize, price:f64, low:f64, net:f64 }
fn outcome(x:&[Candle],k:f64,dynamic:bool)->Exit {
    let open=x[0].open;
    let mut low=open;
    let mut armed=false;
    let mut prev=open;
    let mut velocity=0.0;
    for (i,v) in x.iter().enumerate() {
        low=low.min(v.low);
        let speed=v.close/prev-1.0;
        let net=k*v.close/open-1.0;
        armed|=net>=0.001;
        if dynamic && armed && i>0 && speed<velocity && i+1<x.len() {
            // No information from the execution candle except its opening price.
            let price=x[i+1].open;
            return Exit{end:i+1,price,low:low.min(price),net:k*price/open-1.0};
        }
        prev=v.close;
        velocity=speed;
    }
    Exit{end:x.len(),price:prev,low,net:k*prev/open-1.0}
}

struct Account {
    equity:f64,peak:f64,drawdown:f64,trades:usize,wins:usize,costs:f64,available:usize,
}
impl Account {
    fn new(c:Config)->Self {
        Self{equity:c.capital,peak:c.capital,drawdown:0.0,trades:0,wins:0,costs:0.0,available:0}
    }
    fn mark(&mut self,value:f64)->Result<(),String>{
        if !value.is_finite() || value<=0.0 {return Err("Saldo sazonal inválido.".into());}
        self.peak=self.peak.max(value);
        self.drawdown=self.drawdown.max(1.0-value/self.peak);
        Ok(())
    }
    fn enter(&mut self,i:usize,x:&[Candle],exit:Exit,k:f64,c:Config)->Result<(),String>{
        if i<self.available || self.drawdown>=c.max_drawdown {return Ok(());}
        let stake=self.equity*c.fraction;
        if stake<c.min_order {return Ok(());}
        let open=x[0].open;
        // Only already committed outcomes are booked ahead. While this trade is
        // active no entry or model decision may use its future account state.
        for v in &x[..exit.end] {self.mark(self.equity+stake*(k*v.close/open-1.0))?;}
        self.equity+=stake*exit.net;
        self.mark(self.equity)?;
        self.trades+=1;
        self.wins+=usize::from(exit.net>0.0);
        self.costs+=stake*(exit.price/open)*(1.0-k);
        self.available=i+exit.end;
        if !self.costs.is_finite(){return Err("Custos fora de escala.".into());}
        Ok(())
    }
    fn json(&self)->String {
        format!(r#"{{"equity":{},"trades":{},"wins":{},"drawdown":{},"costs":{}}}"#,
            self.equity,self.trades,self.wins,self.drawdown,self.costs)
    }
}

pub fn analyze(r:&[Candle],first:usize,c:Config)->Result<String,String> {
    c.validate()?;
    if r.len()<2 || first>=r.len(){return Ok("null".into());}
    validate_spacing(r)?;
    let step=r[1].time-r[0].time;
    if !matches!(step,60_000|300_000|900_000) || r[0].time%step!=0 {
        return Ok("null".into());
    }
    let h=(HOUR/step) as usize;
    let skip=(((HOUR-r[0].time%HOUR)%HOUR)/step) as usize;
    if first<skip {return Ok("null".into());}
    let r=&r[skip..];
    let train_cut=(first-skip)/h;
    let cut=(first-skip).div_ceil(h);
    let total=r.len()/h;
    if train_cut<5 || total<cut+4 {return Ok("null".into());}
    if r.iter().any(|v| !v.volume.is_finite() || v.volume<0.0 ||
        ![v.open,v.high,v.low,v.close].iter().all(|p|p.is_finite() && *p>0.0)
        || v.high<v.close.max(v.open) || v.low>v.close.min(v.open)) {
        return Err("OHLCV sazonal inválido.".into());
    }
    let hours=r.chunks_exact(h).map(summarize).collect::<Vec<_>>();
    let k=(1.0-c.fee).powi(2)*(1.0-c.slippage)/(1.0+c.slippage);
    let mut hist=History{all:Cell::default(),groups:[Cell::default();8],hours:[Cell::default();24],
        days:[Cell::default();7],slots:[Cell::default();SLOTS]};
    let mut base=Account::new(c);
    let mut calendar=Account::new(c);
    let mut adaptive=Account::new(c);
    let mut profile=String::new();
    let mut signals=Vec::new();
    for t in 4..=total-4 {
        // At time t the most recent complete label starts at t-4.
        let j=t-4;
        let y=k*r[t*h-1].close/r[j*h].open-1.0;
        let s=slot(r[j*h].time);
        hist.observe((j>=5).then(||state(&hours,j)),s,hours[j],y);
        let cell=hist.slots[s];
        if ![hist.all.net,cell.volume,cell.volatility].iter().all(|x|x.is_finite()){
            return Err("Estatísticas sazonais fora de escala.".into());
        }
        if t==train_cut {profile=hist.profile();}
        if t<cut {continue;}
        let i=t*h;
        let time=r[i].time;
        let Some((plain,expected))=hist.predict(state(&hours,t),slot(time)) else {continue;};
        let x=&r[i..i+4*h];
        if plain>0.0 || expected>0.0 {
            let fixed=outcome(x,k,false);
            if plain>0.0 {base.enter(i,x,fixed,k,c)?;}
            if expected>0.0 {
                let exit=outcome(x,k,true);
                let exit_time=time.checked_add(step*exit.end as u64).ok_or("Horário fora de escala")?;
                if !exit.net.is_finite() || !expected.is_finite(){return Err("Previsão inválida.".into());}
                let marks=x[..exit.end].iter().map(|v|v.close).collect::<Vec<_>>();
                signals.push(format!(r#"{{"time":{time},"expected":{expected},"open":{},"close":{},"exit_time":{exit_time},"net":{},"low":{},"marks":{marks:?}}}"#,
                    x[0].open,exit.price,exit.net,exit.low));
                calendar.enter(i,x,fixed,k,c)?;
                adaptive.enter(i,x,exit,k,c)?;
            }
        }
    }
    Ok(format!(r#"{{"base":{},"calendar":{},"adaptive":{},"profile":[{profile}],"signals":[{}]}}"#,
        base.json(),calendar.json(),adaptive.json(),signals.join(",")))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fortaleza_and_next_open() {
        assert_eq!(slot(0),69);
        assert_eq!(slot(99*HOUR),0);
        let mut x=crate::data::synthetic(16);
        x[0].open=100.0;x[0].close=101.0;x[1].close=101.1;x[2].open=99.0;x[2].low=1.0;
        x[0].low=100.0;x[1].low=100.0;
        let e=outcome(&x,1.0,true);
        assert_eq!(e.end,2);
        assert_eq!(e.price,99.0);
        assert_eq!(e.low,99.0);
        assert!(e.net<0.0);
    }
    #[test]
    fn frozen_profile_causal_prediction_and_no_overlap() {
        let mut r=crate::data::synthetic(4*72);
        for v in &mut r {v.open=100.0;v.low=100.0;v.high=102.0;v.close=102.0;v.volume=1.0;}
        let a=analyze(&r,4*48,Config::default()).unwrap();
        assert_eq!(a.matches("\"trades\":6").count(),2);
        assert_eq!(a.matches("\"expected\":").count(),21);
        let rounded=analyze(&r,4*48+1,Config::default()).unwrap();
        assert_eq!(rounded.matches("\"expected\":").count(),20);
        assert_eq!(analyze(&r,2,Config::default()).unwrap(),"null");
        for v in &mut r[4*48..] { v.close=99.0; v.low=99.0; }
        let b=analyze(&r,4*48,Config::default()).unwrap();
        let frozen=|s:&str|s.split("\"profile\":[").nth(1).unwrap().split(",\"open\":").next().unwrap().to_owned();
        assert_eq!(frozen(&a),frozen(&b));
    }
}
