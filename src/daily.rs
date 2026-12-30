//! UTC hourly paper simulation. A single chronological series represents one asset.
//! A day is scored with yesterday's frozen parameters. No target-based early exits.
use crate::{backtest::Config, data::{validate_spacing, Candle}};

const DAY:u64 = 86_400_000;
const TARGET:f64 = 0.001; // Net target on stake. Distinct from the daily equity indicator.
const NAMES:[&str;4] = ["baixa calma","alta calma","baixa ampla","alta ampla"];
const PRIOR:f64 = 12.0;

#[derive(Clone, Copy, Default)]
struct Counts {
    n: usize, wins: usize, losses: usize, hits: usize,
    gains: f64, loss_sum: f64, minutes: f64,
}
impl Counts {
    fn add(&mut self, r:f64, hit:Option<usize>) {
        self.n+=1;
        if r>0.0 { self.wins+=1; self.gains+=r; }
        if r<0.0 { self.losses+=1; self.loss_sum-=r; }
        if let Some(t)=hit { self.hits+=1; self.minutes+=t as f64; }
    }
}

#[derive(Clone, Copy, Default)]
struct History { pooled:Counts, groups:[Counts;4] }

fn ratio(a:f64,b:f64)->f64 { if b>0.0 {a/b} else {0.0} }
fn optional(t:Option<f64>)->String {t.map_or_else(||"null".into(), |x|x.to_string())}

impl History {
    // Shrink the entire joint distribution, including target times, to pooled history.
    fn estimate(&self, i:usize)->(f64,String) {
        let g=self.groups[i];
        let p=self.pooled;
        let w=PRIOR/p.n as f64;
        let n=g.n as f64+PRIOR;
        let wins=g.wins as f64+w*p.wins as f64;
        let losses=g.losses as f64+w*p.losses as f64;
        let hits=g.hits as f64+w*p.hits as f64;
        let gain=ratio(g.gains+w*p.gains,wins);
        let loss=ratio(g.loss_sum+w*p.loss_sum,losses);
        let ev=(wins*gain-losses*loss)/n;
        let eta=optional((hits>0.0).then(|| (g.minutes+w*p.minutes)/hits));
        (ev,format!(r#""bucket":"{}","n":{},"p_win":{},"p_loss":{},"avg_gain":{},"avg_loss":{},"expected":{},"p_target":{},"eta_min":{}"#,
            NAMES[i],g.n,wins/n,losses/n,gain,loss,ev,hits/n,eta))
    }
}

// The state is known before the current opening auction. Ties count as nonnegative.
fn bucket(prev:&[Candle], threshold:f64)->usize {
    let open=prev[0].open;
    let high=prev.iter().map(|r|r.high).fold(0.0,f64::max);
    let low=prev.iter().map(|r|r.low).fold(open,f64::min);
    usize::from(prev.last().unwrap().close>=open)+2*usize::from((high-low)/open>=threshold)
}

// Independent open-to-close daily account. The first UTC day is context only.
fn swing_account(r:&[Candle], width:usize, first:usize, cfg:Config, k:f64)->Result<String,String> {
    let mut hist=History::default();
    let mut equity=cfg.capital;
    let mut peak=equity;
    let mut drawdown=0.0_f64;
    let mut halted=false;
    let mut days=Vec::new();
    for (d,day) in r.chunks_exact(width).enumerate().skip(1) {
        let b=bucket(&r[(d-1)*width..d*width],0.04);
        let start=equity;
        let mut stake=0.0;
        let mut params=String::new();
        let mut action="";
        if d>=first {
            // With only one preceding day there are no labeled day pairs yet.
            let expected;
            if hist.pooled.n==0 {
                expected=0.0;
                params=format!(r#""bucket":"{}","n":0,"p_win":null,"expected":null"#,NAMES[b]);
            } else {
                (expected,params)=hist.estimate(b);
            }
            action=if halted {"suspenso"}
                else if start*cfg.fraction<cfg.min_order {"ordem mínima"}
                else if hist.groups[b].n<12 {"amostra insuficiente"}
                else if expected<=0.0 {"expectativa insuficiente"}
                else {stake=start*cfg.fraction; "entrada"};
        }
        let open=day[0].open;
        let close=day[width-1].close;
        let actual=k*close/open-1.0;
        if !actual.is_finite() || actual<=-1.0 {return Err("Retorno diário inválido.".into());}
        let hit=day.iter().position(|v|k*v.close/open-1.0>=TARGET).map(|i|(i+1)*(1440/width));
        hist.pooled.add(actual,hit);
        hist.groups[b].add(actual,hit);
        if !hist.pooled.gains.is_finite(){return Err("Histórico diário fora de escala.".into());}
        if d<first {continue;}
        if stake>0.0 {
            for v in day {
                let mark=start+stake*(k*v.close/open-1.0);
                if !mark.is_finite() || mark<=0.0 {return Err("Saldo diário inválido.".into());}
                peak=peak.max(mark);
                drawdown=drawdown.max(1.0-mark/peak);
                halted |= drawdown>=cfg.max_drawdown;
            }
        }
        equity=start+stake*actual;
        let ret=equity/start-1.0;
        let costs=stake*(close/open)*(1.0-k);
        if !costs.is_finite() || !ret.is_finite(){return Err("Métricas diárias inválidas.".into());}
        let oracle_ret=cfg.fraction*actual.max(0.0);
        days.push(format!(r#"{{"date_ms":{},{},"action":"{action}","actual":{actual},"start":{start},"end":{equity},"ret":{ret},"trades":{},"wins":{},"costs":{costs},"hit":{},"oracle_ret":{oracle_ret}}}"#,
            day[0].time,params,usize::from(stake>0.0),usize::from(stake*actual>0.0),ret>=0.1));
    }
    Ok(format!(r#"{{"equity":{equity},"drawdown":{drawdown},"halted":{halted},"days":[{}]}}"#,days.join(",")))
}

pub fn run(rows:&[Candle],cfg:Config,days:usize)->Result<String,String> {
    cfg.validate()?;
    validate_spacing(rows)?;
    let step=rows[1].time-rows[0].time;
    if !matches!(step,60_000|300_000|900_000) || rows[0].time%step!=0 {
        return Err("Use velas UTC de 1, 5 ou 15 minutos alinhadas.".into());
    }
    let h=(3_600_000/step) as usize;
    let skip=(((DAY-rows[0].time%DAY)%DAY)/step) as usize;
    let total=rows.len().saturating_sub(skip)/(24*h);
    if days==0 || total<=days {
        return Err("Reserve ao menos um dia UTC completo de treino antes dos dias de teste.".into());
    }
    let r=&rows[skip..skip+total*24*h];
    if r.iter().any(|v| ![v.open,v.high,v.low,v.close].iter().all(|x| x.is_finite() && *x>0.0)
        || v.low>v.open.min(v.close) || v.high<v.open.max(v.close)) {
        return Err("OHLC inválido.".into());
    }
    let k=(1.0-cfg.fee).powi(2)*(1.0-cfg.slippage)/(1.0+cfg.slippage);
    let first=total-days;
    let mut hist=History::default();
    let mut equity=cfg.capital;
    let mut peak=equity;
    let mut drawdown=0.0_f64;
    let mut halted=false;
    let mut err=0.0;
    let mut zero=0.0;
    let mut brier=0.0;
    let mut models=Vec::new();
    let mut predictions=Vec::new();
    let mut daily=Vec::new();

    for d in 0..total {
        let slice=&r[d*24*h..(d+1)*24*h];
        let date_ms=slice[0].time;
        let testing=d>=first;
        let start=equity;
        // Ex-post upper bound for this hourly schedule only. No effect on trading.
        let mut oracle=1.0_f64;
        let (mut trades,mut wins,mut costs)=(0_usize,0_usize,0.0);
        let mut dd=1.0-equity/peak;
        let mut next=hist;
        if testing {
            let params=(0..4).map(|b|format!("{{{}}}",hist.estimate(b).1)).collect::<Vec<_>>();
            models.push(format!(r#"{{"date_ms":{date_ms},"train_hours":{},"buckets":[{}]}}"#,hist.pooled.n,params.join(",")));
        }
        for j in 0..24 {
            let pos=(24*d+j)*h;
            if pos==0 { continue; } // First hour supplies the initial state.
            let b=bucket(&r[pos-h..pos],0.01);
            let hour=&r[pos..pos+h];
            let open=hour[0].open;
            let mut expected=0.0;
            let mut params=String::new();
            let mut action="";
            let mut stake=0.0;
            if testing {
                (expected,params)=hist.estimate(b);
                action=if halted {"suspenso"}
                    else if equity*cfg.fraction<cfg.min_order {"ordem mínima"}
                    else if hist.groups[b].n<12 {"amostra insuficiente"}
                    else if expected<=0.0 {"expectativa insuficiente"}
                    else {stake=equity*cfg.fraction; "entrada"};
            }
            // Only after sizing do we inspect the current hour. The target is diagnostic.
            let close=hour[h-1].close;
            let actual=k*close/open-1.0;
            let hit=hour.iter().position(|v| k*v.close/open-1.0>=TARGET)
                .map(|i|(i+1)*(step as usize/60_000));
            next.pooled.add(actual,hit);
            next.groups[b].add(actual,hit);
            if !next.pooled.gains.is_finite() || !actual.is_finite() || actual<=-1.0 {
                return Err("Retorno fora de escala.".into());
            }
            if !testing { continue; }
            oracle*=1.0+cfg.fraction*actual.max(0.0);
            if !oracle.is_finite(){return Err("Teto diário fora de escala".into());}
            let mut mae_intra=0.0_f64;
            let pnl=stake*actual;
            let fee_cost=stake*(close/open)*(1.0-k);
            for v in hour {
                mae_intra=mae_intra.min(k*v.low/open-1.0);
                if stake>0.0 {
                    let mark=equity+stake*(k*v.close/open-1.0);
                    if !mark.is_finite() || mark<=0.0 { return Err("Saldo inválido.".into()); }
                    peak=peak.max(mark);
                    dd=dd.max(1.0-mark/peak);
                    drawdown=drawdown.max(dd);
                    halted |= drawdown>=cfg.max_drawdown;
                }
            }
            equity+=pnl;
            trades+=usize::from(stake>0.0);
            wins+=usize::from(pnl>0.0);
            costs+=fee_cost;
            err+=(expected-actual).abs();
            zero+=actual.abs();
            let p=(hist.groups[b].wins as f64+PRIOR*hist.pooled.wins as f64/hist.pooled.n as f64)
                /(hist.groups[b].n as f64+PRIOR);
            brier+=(p-if actual>0.0 {1.0} else {0.0}).powi(2);
            let target_min=optional(hit.map(|v|v as f64));
            predictions.push(format!(r#"{{"time":{},{},"action":"{action}","open":{open},"close":{close},"actual":{actual},"target_min":{target_min},"mae_intra":{mae_intra},"stake":{stake},"pnl":{pnl},"costs":{fee_cost},"equity":{equity}}}"#,hour[0].time,params));
        }
        hist=next;
        if testing {
            let ret=equity/start-1.0;
            let hold_ret=cfg.fraction*(k*slice.last().unwrap().close/slice[0].open-1.0);
            if ![ret,hold_ret,costs,err,zero].iter().all(|x|x.is_finite()) {
                return Err("Métricas fora de escala.".into());
            }
            let oracle_ret=oracle-1.0;
            daily.push(format!(r#"{{"date_ms":{date_ms},"start":{start},"end":{equity},"ret":{ret},"trades":{trades},"wins":{wins},"costs":{costs},"drawdown":{dd},"oracle_ret":{oracle_ret},"hold_ret":{hold_ret},"hit":{}}}"#,ret>=0.1));
        }
    }
    let n=predictions.len() as f64;
    let hold_equity=cfg.capital*(1.0+cfg.fraction*(k*r.last().unwrap().close/r[first*24*h].open-1.0));
    if !hold_equity.is_finite() {return Err("Referência fora de escala.".into());}
    let cycles=crate::cycles::analyze(r,first*24*h,cfg)?;
    let season=crate::season::analyze(r,first*24*h,cfg)?;
    let swing=swing_account(r,24*h,first,cfg,k)?;
    Ok(format!(r#"{{"version":"0.9.4","mode":"daily","step_ms":{step},"initial":{},"equity":{equity},"hold_equity":{hold_equity},"drawdown":{drawdown},"halted":{halted},"target":{TARGET},"mae_model":{},"mae_zero":{},"brier":{},"days":[{}],"predictions":[{}],"swing":{swing},"cycles":{cycles},"season":{season},"models":[{}]}}"#,
        cfg.capital,err/n,zero/n,brier/n,daily.join(","),predictions.join(","),models.join(",")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::synthetic;

    #[test]
    fn frozen_day_and_first_decision_ignore_unseen_prices() {
        let mut r=synthetic(96*4);
        let before=run(&r,Config::default(),2).unwrap();
        for x in &mut r[192..288] { x.close=x.open*1.05; x.high=x.close; }
        let after=run(&r,Config::default(),2).unwrap();
        let first=|s:&str|s.split("\"predictions\":[").nth(1).unwrap().split("\"close\":").next().unwrap().to_string();
        let models=|s:&str|s.split("\"models\":[").nth(1).unwrap().to_string();
        assert_eq!(first(&before),first(&after));
        assert_eq!(models(&before).split("]},{").next(),models(&after).split("]},{").next());
        assert_ne!(models(&before),models(&after));
        assert!(before.contains("\"train_hours\":47"));
        assert!(before.contains("\"train_hours\":71"));
    }

    #[test]
    fn advancing_training_cut_reconstructs_identical_forecasts() {
        let r=synthetic(96*5);
        let long=run(&r,Config::default(),3).unwrap();
        let shifted=run(&r,Config::default(),2).unwrap();
        let model_tail=|s:&str|s.split("\"models\":[").nth(1).unwrap().to_owned();
        assert!(model_tail(&long).ends_with(&model_tail(&shifted)));
        let forecasts=|s:&str|s.split("\"swing\":").next().unwrap().split("{\"time\":").skip(1)
            .map(|entry|entry.split(",\"action\":").next().unwrap().to_owned())
            .collect::<Vec<_>>();
        let old=forecasts(&long);
        let current=forecasts(&shifted);
        assert_eq!(current.len(),48);
        assert_eq!(&old[24..],current.as_slice());
    }

    #[test]
    fn flat_prices_are_idle_and_missing_days_rejected() {
        let mut r=synthetic(96*3);
        for x in &mut r {x.open=1.0;x.close=1.0;x.low=1.0;x.high=1.0;}
        assert!(run(&r,Config::default(),3).is_err());
        let out=run(&r,Config::default(),2).unwrap();
        assert_eq!(out.matches("\"action\":\"expectativa insuficiente\"").count(),48);
        assert_eq!(out.split("\"swing\":").next().unwrap().matches("\"trades\":0").count(),2);
        assert!(out.contains("\"equity\":100,"));
    }
}

#[cfg(test)]
mod swing_tests {
    use super::*;

    #[test]
    fn daily_signal_is_frozen_and_balance_tracks_executed_trades() {
        let mut r=crate::data::synthetic(96*15);
        for x in &mut r {x.open=100.0;x.low=100.0;x.close=102.0;x.high=102.0;}
        let cfg=Config::default();
        let k=(1.0-cfg.fee).powi(2)*(1.0-cfg.slippage)/(1.0+cfg.slippage);
        let before=swing_account(&r,96,13,cfg,k).unwrap();
        assert_eq!(before.matches("\"trades\":1").count(),2);
        let balance=|s:&str|s.split("\"equity\":").nth(1).unwrap().split(',').next().unwrap().parse::<f64>().unwrap();
        assert!((balance(&before)-cfg.capital*(1.0+cfg.fraction*(k*1.02-1.0)).powi(2)).abs()<1e-9);
        for x in &mut r[13*96..14*96] {x.low=90.0;x.close=90.0;}
        let after=swing_account(&r,96,13,cfg,k).unwrap();
        let first_signal=|s:&str|s.split("\"days\":[").nth(1).unwrap().split(",\"actual\":").next().unwrap().to_owned();
        assert_eq!(first_signal(&before),first_signal(&after));
        assert!((balance(&after)-cfg.capital*(1.0+cfg.fraction*(k*0.9-1.0))).abs()<1e-9);
        assert_eq!(after.matches("\"trades\":1").count(),1);
    }
}
