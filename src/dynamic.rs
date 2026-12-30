//! Research-only simulator. All signals at open i depend on bars strictly before i.
use crate::{backtest::Config, data::{Candle,validate_spacing}};
const D:usize=10;
type X=[f64;D];

fn inputs(rows:&[Candle],i:usize,h:usize)->X {
    let c=rows[i-1];
    let momentum=|k:usize| (c.close/rows[i-k-1].close-1.0).clamp(-0.2,0.2);
    let hour=&rows[i-h..i];
    let volume=hour.iter().map(|x|x.volume).sum::<f64>();
    let total=hour.iter().filter_map(|x|x.flow).map(|v|v.0).sum::<f64>();
    let count=|bars:&[Candle]|bars.iter().filter_map(|x|x.flow).map(|v|v.1 as f64).sum::<f64>();
    let imbalance=if c.flow.is_some()&&volume>0.0{2.0*total/volume-1.0}else{0.0};
    let activity=((count(hour)+1.0)/(count(&rows[i-4*h..i])/4.0+1.0)).ln();
    let short=if h>=12 {momentum(1)}else{0.0};
    let range=hour.iter().map(|b| (b.high-b.low)/b.open).sum::<f64>()/h as f64;
    [1.0,short*100.0,momentum(h/4)*100.0,momentum(h)*50.0,momentum(4*h)*25.0,
     imbalance,activity,range*100.0,(c.volume*h as f64/volume.max(1e-12)).ln_1p(),momentum(h).abs()*50.0]
}

// Ridge regression by regularized normal equations, with an unpenalized intercept.
fn fit(x:&[X],r:&[Candle],start:usize,end:usize,horizon:usize)->X {
    if horizon == 0 || end.saturating_sub(start) < horizon { return [0.0;D]; }
    let mut a=[[0.0;D+1];D];
    for i in start..=end-horizon {
        let y=(r[i+horizon-1].close/r[i].open-1.0).clamp(-0.3,0.3);
        for j in 0..D {
            for k in 0..D {a[j][k]+=x[i][j]*x[i][k];}
            a[j][D]+=x[i][j]*y;
        }
    }
    for j in 1..D {a[j][j]+=0.01*(end-start) as f64;}
    for j in 0..D {
        let pivot=a[j][j];
        for k in j..=D {a[j][k]/=pivot;}
        let row=a[j];
        for i in 0..D {if i!=j{
            let m=a[i][j];
            for k in j..=D {a[i][k]-=m*row[k];}
        }}
    }
    std::array::from_fn(|j|a[j][D])
}
fn dot(x:X,w:X)->f64{x.iter().zip(w).map(|(a,b)|a*b).sum()}
fn net(ratio:f64,c:Config)->f64{ratio*(1.0-c.slippage)/(1.0+c.slippage)*(1.0-c.fee).powi(2)-1.0}
#[derive(Clone,Copy)]
struct Context { regime:&'static str, risk:f64 }

// Efficiency of a directional move relative to total absolute movement.
// At decision i the most recent known close is i-1.
fn context(r:&[Candle],i:usize,h:usize)->Context {
    if i<4*h+1{return Context{regime:"aquecimento",risk:0.0};}
    let last=r[i-1].close;
    let prev=r[i-h-1].close;
    let first=r[i-4*h-1].close;
    let mut path=0.0;
    let mut tr=0.0;
    for k in i-4*h..i{
        let prior=r[k-1].close;
        path+=(r[k].close-prior).abs();
        tr+=r[k].high.max(prior)-r[k].low.min(prior);
    }
    let risk=(tr/(4*h) as f64/last).max(1e-8);
    let efficiency=(last-first)/path.max(1e-12);
    let regime=if (last-prev).abs()>risk*last && (prev-first).abs()>risk*last && (last-prev)*(prev-first)<0.0 {
        if last>prev {"reversão de alta"}else{"reversão de baixa"}
    }else if efficiency>0.25{"alta"}else if efficiency< -0.25{"baixa"}else{"lateral"};
    Context{regime,risk}
}
#[derive(Clone, Copy, Default)]
struct Rule {
    enter: bool,
    exit: Option<&'static str>,
}

// The observation at j is complete when opening j+1. Compare against
// windows ending at j-1. Neither features nor thresholds use the fill bar.
fn price_rules(r: &[Candle], h: usize, c: Config) -> Vec<[Rule; 3]> {
    use std::collections::VecDeque;
    let day = 24 * h;
    let week = 7 * day;
    let mut highs = VecDeque::<usize>::new();
    let mut lows = VecDeque::<usize>::new();
    let mut rules = vec![[Rule::default(); 3]; r.len()];
    for j in 0..r.len()-1 {
        let last = r[j].close;
        let row = &mut rules[j + 1];
        if j >= week {
            if r[j + 1].time / 86_400_000 != r[j].time / 86_400_000 {
                let ratio = last / r[j-week].close;
                row[0].enter = net(ratio, c) > 0.0;
                row[0].exit = (ratio <= 1.0).then_some("tendência de 7 dias não positiva");
            }
            row[1].enter = last > r[highs[0]].high;
            row[1].exit = (last < r[lows[0]].low).then_some("perdeu a mínima de 48 h");
        }
        if j >= day {
            // Two centered passes avoid cancellation. Bounded to 96, 288 or 1440
            // bars regardless of file size, with no allocation per window.
            let bars = &r[j-day..j];
            let anchor = bars[0].close;
            let mean = anchor + bars.iter().map(|b| b.close - anchor).sum::<f64>() / day as f64;
            let variance = bars.iter().map(|b| (b.close - mean).powi(2)).sum::<f64>() / day as f64;
            row[2].enter = last < mean - 2.0 * variance.sqrt();
            row[2].exit = (last >= mean).then_some("retorno à média de 24 h");
        }
        // Monotone queues keep seven-day highs and two-day lows in O(n).
        while highs.front().is_some_and(|&k| k + week <= j) { highs.pop_front(); }
        while highs.back().is_some_and(|&k| r[k].high <= r[j].high) { highs.pop_back(); }
        highs.push_back(j);
        while lows.front().is_some_and(|&k| k + 2*day <= j) { lows.pop_front(); }
        while lows.back().is_some_and(|&k| r[k].low >= r[j].low) { lows.pop_back(); }
        lows.push_back(j);
    }
    rules
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct FastPlan {
    signal: &'static str,
    reason: &'static str,
    target: f64,
    stop: f64,
    scale: f64,
}

type Setup = Result<FastPlan, &'static str>;

// Compute once per decision. Every price and every flow value precedes i.
// Amplitude is a feasibility screen, not a forecast of the next return.
fn fast_setups(r: &[Candle], i: usize, h: usize, c: Config) -> [Setup; 3] {
    let quarter = h / 4;
    if i < h { return [Err("aquecimento"); 3]; }
    let hour = &r[i-h..i];
    let last = r[i-1];
    let amplitude = hour.chunks_exact(quarter).map(|bars| {
        let high = bars.iter().map(|b| b.high).fold(f64::NEG_INFINITY, f64::max);
        let low = bars.iter().map(|b| b.low).fold(f64::INFINITY, f64::min);
        (high - low) / bars[0].open
    }).sum::<f64>() / 4.0;
    let trend = last.close / hour[0].open - 1.0;
    let potential = net(1.0 + amplitude, c);
    if !potential.is_finite() || potential <= 0.0 {
        return [Err("amplitude insuficiente para custos"); 3];
    }
    let volume = hour.iter().map(|b| b.volume).sum::<f64>() / h as f64;
    if last.volume <= 0.0 || last.volume < volume {
        return [Err("volume insuficiente"); 3];
    }
    if last.flow.is_some_and(|(buy, count)| count == 0 || buy < 0.5 * last.volume) {
        return [Err("pressão compradora insuficiente"); 3];
    }
    if last.close <= last.open {
        return [Err("vela sem alta"); 3];
    }
    let prior = &r[i-1-quarter..i-1];
    let high = prior.iter().map(|b| b.high).fold(f64::NEG_INFINITY, f64::max);
    let low = prior.iter().map(|b| b.low).fold(f64::INFINITY, f64::min);
    let mean = hour.iter().map(|b| b.close).sum::<f64>() / h as f64;
    let plan = |signal: &'static str, reason: &'static str| FastPlan {
        signal, reason, target: 0.5 * potential,
        stop: net(1.0 - (0.5 * amplitude).min(0.5), c), scale: 1.0,
    };
    let impulse = if last.close > high {
        Ok(plan("impulso", "fechamento acima da máxima anterior de 15 min"))
    } else { Err("sem rompimento de 15 min") };
    let bounce = if low / mean <= 1.0 - 0.5 * amplitude &&
                    last.close > r[i-2].close && last.close < mean {
        Ok(plan("recuperação", "reação após fundo, ainda abaixo da média de 1 h"))
    } else { Err("sem recuperação abaixo da média") };
    let selected = if trend <= -2.0 * amplitude {
        Err("baixa forte em 1 h")
    } else if trend > 0.0 {
        impulse
    } else {
        bounce
    }.map(|p| FastPlan { scale: (0.01 / amplitude).min(1.0), ..p });
    [impulse, bounce, selected]
}

// Paper observations are independent of the funded account. Consume only
// trades whose exit opening price is strictly earlier than today's order.
#[derive(Default)]
struct Evidence {
    pending: Option<(usize,FastPlan)>,
    samples: std::collections::VecDeque<f64>,
}
impl Evidence {
    fn observe(&mut self,r:&[Candle],i:usize,h:usize,c:Config,setup:Setup){
        if let Some((j,plan))=self.pending{
            let marked=net(r[i-1].close/r[j].open,c);
            if marked<=plan.stop || marked>=plan.target || i-j>=h/4{
                self.samples.push_back(net(r[i].open/r[j].open,c));
                if self.samples.len()>40 {self.samples.pop_front();}
                self.pending=None;
            }
        }else if let Ok(plan)=setup{
            self.pending=Some((i,plan));
        }
    }
    fn approve(&self,plan:FastPlan)->Setup{
        if self.samples.len()<40{return Err("menos de 40 observações");}
        if self.samples.iter().take(20).sum::<f64>()<=0.0 ||
           self.samples.iter().skip(20).sum::<f64>()<=0.0 {
            return Err("ganho líquido não confirmado nos dois blocos");
        }
        Ok(plan)
    }
}
fn evidence_filter(r:&[Candle],h:usize,c:Config)->Vec<Setup>{
    let mut history=[Evidence::default(),Evidence::default()];
    let mut decisions=vec![Err("aquecimento");r.len()];
    for i in h..r.len(){
        let plan=fast_setups(r,i,h,c)[2];
        let idx=usize::from(matches!(plan,Ok(p) if p.signal=="recuperação"));
        decisions[i]=plan.and_then(|p|history[idx].approve(p));
        for (k,hist) in history.iter_mut().enumerate(){
            hist.observe(r,i,h,c,if k==idx{plan}else{Err("outro sinal")});
        }
    }
    decisions
}
#[derive(Clone,Copy)]
struct Position{index:usize, stake:f64, score:Option<f64>,ctx:Context,fast:Option<FastPlan>}
struct Account{
    cash:f64,peak:f64,dd:f64,halted:bool,position:Option<Position>,trades:Vec<String>,
    wins:usize,points:Vec<f64>,duration:usize,
}
impl Account{
 fn new(v:f64)->Self{Self{cash:v,peak:v,dd:0.0,halted:false,position:None,trades:vec![],wins:0,points:vec![v],duration:0}}
 fn mark(&mut self,value:f64,c:Config){
    self.peak=self.peak.max(value);
    self.dd=self.dd.max(1.0-value/self.peak);
    self.halted|=self.dd>=c.max_drawdown;
 }
 fn close(&mut self,r:&[Candle],i:usize,price:f64,time:u64,reason:&str,c:Config){
    let p=self.position.take().unwrap();
    let ratio=price/r[p.index].open;
    let pnl=p.stake*net(ratio,c);
    self.cash+=pnl;
    self.mark(self.cash,c);
    self.wins+=usize::from(pnl>0.0);
    self.duration+=i-p.index;
    let entry=r[p.index].open;
    let mut high=entry.max(price);
    let mut low=entry.min(price);
    let mut path=vec![entry];
    for bar in &r[p.index..i]{
        high=high.max(bar.high);low=low.min(bar.low);path.push(bar.close);
    }
    path.push(price);
    let gross=p.stake*(ratio-1.0);
    let cause=if pnl>=0.0{"sem perda"}else if gross>=0.0{"custos superaram o ganho bruto"}else if net(high/entry,c)>0.0{"recuo após máxima positiva"}else{"máxima não cobriu custos"};
    let estimate = p.score.map_or_else(|| "null".to_owned(), |score| score.to_string());
    let reward = p.score.map_or_else(|| "null".to_owned(), |score| (score/(2.0*p.ctx.risk.max(1e-8))).to_string());
    let detail = p.fast.map_or_else(String::new, |plan| format!(
        r#","entry_signal":"{}","entry_reason":"{}","target_net":{},"stop_net":{}"#,
        plan.signal, plan.reason, plan.target, plan.stop
    ));
    self.trades.push(format!(r#"{{"open_time":{},"exit_time":{},"bars":{},"open":{},"close":{},"stake":{},"entry_estimate":{},"reason":"{}","cost_impact":{},"pnl":{},"equity":{},"regime":"{}","atr_pct":{},"reward_risk":{},"mfe":{},"mae":{},"gross":{},"diagnosis":"{}","path":{:?}{}}}"#,r[p.index].time,time,i-p.index,entry,price,p.stake,estimate,reason,gross-pnl,pnl,self.cash,p.ctx.regime,p.ctx.risk,reward,high/entry-1.0,low/entry-1.0,gross,cause,path,detail));
 }
 fn fast_step(&mut self, r: &[Candle], i: usize, h: usize, setup: Setup, c: Config) -> &'static str {
    if let Some(p) = self.position {
        let plan = p.fast.expect("posição curta requer plano");
        let marked = net(r[i-1].close / r[p.index].open, c);
        let reason = if self.halted { "limite de perda" }
            else if marked <= plan.stop { "stop líquido" }
            else if marked >= plan.target { "alvo líquido" }
            else if i - p.index >= h / 4 { "prazo de 15 min" }
            else { return "posição aberta"; };
        self.close(r, i, r[i].open, r[i].time, reason, c);
        return reason;
    }
    if self.halted { return "limite de perda"; }
    let plan = match setup { Ok(p) => p, Err(reason) => return reason };
    let stake = self.cash * c.fraction * plan.scale;
    if stake < c.min_order { return "ordem mínima"; }
    self.position = Some(Position {
        index: i, stake, score: None, ctx: context(r, i, h), fast: Some(plan),
    });
    if plan.signal == "impulso" { "entrada por impulso" } else { "entrada por recuperação" }
 }
 fn price_step(&mut self, r: &[Candle], i: usize, h: usize, rule: Rule, timed: bool, c: Config) -> &'static str {
    if let Some(p) = self.position {
        let exit = if self.halted {
            Some("limite de perda")
        } else if timed && i - p.index >= 24*h {
            Some("prazo de 24 h")
        } else {
            rule.exit
        };
        if let Some(reason) = exit {
            self.close(r, i, r[i].open, r[i].time, reason, c);
            return "saída nesta abertura";
        }
        return "posição aberta";
    }
    if self.halted { return "limite de perda"; }
    if !rule.enter { return "sem sinal"; }
    let stake = self.cash * c.fraction;
    if stake < c.min_order { return "ordem mínima"; }
    self.position = Some(Position { index: i, stake, score: None, ctx: context(r, i, h), fast: None });
    "entrada"
 }
 fn step(&mut self,r:&[Candle],i:usize,h:usize,score:f64,short:f64,mode:usize,c:Config)->&'static str{
    if let Some(p)=self.position{
        let age=i-p.index;
        let peak=if mode==3 {r[p.index..i].iter().fold(r[p.index].open,|v,x|v.max(x.close))}else{0.0};
        let reason=if self.halted{"limite de perda"}else if mode==1&&age>=4*h{"prazo fixo"}
            else if mode==3 && r[i-1].close<=peak*0.99 {"stop móvel 1%"}
            else if mode==4 && r[i-1].close<=r[p.index].open*(1.0-2.0*p.ctx.risk) {"stop de volatilidade"}
            else if mode>=9 && age>=24*h {"prazo de 24 h"}
            else if mode<9&&mode!=2&&age>=4*h{"tempo máximo"}
            else if matches!(mode, 0 | 5..=8) && short<0.0{"previsão de 1 h negativa"}
            else{""};
        if !reason.is_empty(){self.close(r,i,r[i].open,r[i].time,reason,c);return "saída nesta abertura";}
        return "posição aberta";
    }
    if self.halted{return "limite de perda";}
    if mode>=9 && score<=0.0{return "estimativa líquida de 24 h insuficiente";}
    if mode!=2 && score<=0.0{return "estimativa líquida de 4 h insuficiente";}
    let stake=self.cash*c.fraction;
    if stake<c.min_order{return "ordem mínima";}
    let ctx=context(r,i,h);
    if ctx.regime != "aquecimento" {
        if matches!(mode, 0 | 6 | 7 | 10) && matches!(ctx.regime, "baixa" | "reversão de baixa") {
            return "regime desfavorável";
        }
        if matches!(mode, 0 | 8 | 10) && score < ctx.risk {
            return "retorno abaixo de 1 ATR";
        }
        if mode == 7 && score < 0.5 * ctx.risk {
            return "retorno abaixo de 0,5 ATR";
        }
    }
    self.position=Some(Position{index:i,stake,score:Some(score),ctx,fast:None});
    "entrada"
 }
 fn summary(&self,name:&str)->String{
    format!(r#"{{"name":"{}","equity":{},"drawdown":{},"trades":{},"wins":{},"bars_held":{},"halted":{},"points":{:?}}}"#,name,self.cash,self.dd,self.trades.len(),self.wins,self.duration,self.halted,self.points)
 }
}

// Descriptive only. Each opening is assigned to its first decision reason,
// including position state. Outcomes never feed back into the trading logic.
#[derive(Default)]
struct DecisionAudit {
    positive: usize,
    negative: usize,
    flat: usize,
    incomplete: usize,
    net_sum: f64,
    estimate_sum: f64,
    error_sum: f64,
    baseline_sum: f64,
}

impl DecisionAudit {
    fn observe(&mut self, estimate: f64, realized: Option<f64>) {
        let Some(value) = realized else {
            self.incomplete += 1;
            return;
        };
        if value > 0.0 {
            self.positive += 1;
        } else if value < 0.0 {
            self.negative += 1;
        } else {
            self.flat += 1;
        }
        self.error_sum += (estimate - value).abs();
        self.baseline_sum += value.abs();
        self.net_sum += value;
        self.estimate_sum += estimate;
    }

    fn json(&self, fold: usize, reason: &'static str) -> String {
        let evaluated = self.positive + self.negative + self.flat;
        let mean = |sum: f64| {
            if evaluated == 0 {
                "null".to_owned()
            } else {
                (sum / evaluated as f64).to_string()
            }
        };
        format!(
            r#"{{"fold":{},"reason":"{}","decisions":{},"evaluated":{},"positive":{},"negative":{},"flat":{},"incomplete":{},"mean_net_4h":{},"mean_estimate":{},"mae_model":{},"mae_zero":{}}}"#,
            fold, reason, evaluated + self.incomplete, evaluated, self.positive, self.negative,
            self.flat, self.incomplete, mean(self.net_sum), mean(self.estimate_sum),
            mean(self.error_sum), mean(self.baseline_sum)
        )
    }
}

pub fn run(r:&[Candle],c:Config)->Result<String,String>{
    run_window(r, c, None)
}

/// Some(days) reserves the final days * 24 hours for growing-window evaluation.
pub fn run_window(r: &[Candle], c: Config, test_days: Option<usize>) -> Result<String, String> {
    c.validate()?;
    validate_spacing(r)?;
    if r.len() > 350000 { return Err("Máximo de 350.000 velas".into()); }
    if test_days.is_none() && r.len() < 600 {
        return Err("Use entre 600 e 350.000 velas".into());
    }
    let step=r[1].time-r[0].time;
    let h=match step{60000=>60,300000=>12,900000=>4,_=>return Err("O modo dinâmico usa dados de 1, 5 ou 15 minutos".into())};
    let mid = match test_days {
        None => r.len() / 2,
        Some(days) => {
            let n = days.checked_mul(24 * h).ok_or("Duração de teste inválida")?;
            if n < 4 || n > r.len().saturating_sub(300) {
                return Err("Reserve pelo menos um dia completo e deixe 300 velas para treino".into());
            }
            r.len() - n
        }
    };
    if h == 60 && mid < 580 {
        return Err("Para 1 min, deixe 580 velas de treino ou use 1.160 velas na divisão ao meio".into());
    }
    let warm=4*h+1;
    let mut x=vec![[0.0;D];warm];
    x.extend((warm..r.len()).map(|i|inputs(r,i,h)));
    let rules = price_rules(r, h, c);
    let guarded=evidence_filter(r,h,c);
    let mut books:[Account;18]=std::array::from_fn(|_|Account::new(c.capital));
    let mut folds=vec![];let mut missed=vec![];let mut positive=0;
    let mut selector_rows = Vec::new();
    let mut audit_rows = Vec::new();
    for fold in 0..4{
        let start=mid+(r.len()-mid)*fold/4;
        let end=mid+(r.len()-mid)*(fold+1)/4;
        let w1=fit(&x,r,warm,start,h);
        let w4=fit(&x,r,warm,start,4*h);
        // Avoid fitting on too few completed 24h targets for short 5m files.
        let w24=(start>=warm+24*h+99).then(||fit(&x,r,warm,start,24*h));
        let mut audit = std::collections::BTreeMap::<&'static str, DecisionAudit>::new();
        let mut selector = std::collections::BTreeMap::<&'static str, usize>::new();
        let mut entries=0;
        for i in start..end {
            let score=net(1.0+dot(x[i],w4),c);
            let short=dot(x[i],w1);
            if !score.is_finite()||!short.is_finite(){return Err("Previsão inválida".into());}
            let daily=w24.map_or(0.0,|w|net(1.0+dot(x[i],w),c));
            if !daily.is_finite(){return Err("Previsão diária inválida".into());}
            let setups = fast_setups(r, i, h, c);
            let mut decision="";
            for (mode,b) in books.iter_mut().enumerate(){
                let action = if mode == 17 {
                    b.fast_step(r,i,h,guarded[i],c)
                } else if mode >= 14 {
                    b.fast_step(r, i, h, setups[mode-14], c)
                } else if mode >= 11 {
                    b.price_step(r, i, h, rules[i][mode-11], mode == 13, c)
                } else {
                    b.step(r,i,h,if mode>=9 {daily}else{score},short,mode,c)
                };
                if mode == 17 { *selector.entry(action).or_default() += 1; }
                if mode==0{decision=action;entries+=usize::from(action=="entrada");}
                if let Some(p)=b.position{
                    let mark=b.cash+p.stake*net(r[i].close/r[p.index].open,c);
                    b.mark(mark,c);
                    if i+1==r.len(){b.close(r,i+1,r[i].close,r[i].time+step,"fim dos dados",c);}
                }
            }
            // Ex-post diagnostic only. Overlapping four-hour intervals are not additive.
            let outcome = (i + 4*h <= r.len()).then(|| net(r[i+4*h-1].close/r[i].open, c));
            audit.entry(decision).or_default().observe(score, outcome);
            if let Some(realized) = outcome {
                if realized>0.0{
                    positive+=1;
                    if decision!="entrada"{
                        missed.push(format!(r#"{{"time":{},"reason":"{}","estimate":{},"net_4h":{}}}"#,r[i].time,decision,score,realized));
                    }
                }
            }
        }
        selector_rows.extend(selector.into_iter().map(|(reason, count)| format!(
            r#"{{"fold":{},"reason":"{}","decisions":{}}}"#, fold + 1, reason, count
        )));
        audit_rows.extend(audit.into_iter().map(|(reason, stats)| stats.json(fold + 1, reason)));
        for b in &mut books{
            let value=b.position.map_or(b.cash,|p|b.cash+p.stake*net(r[end-1].close/r[p.index].open,c));
            b.points.push(value);
        }
        folds.push(format!(r#"{{"train_end":{},"start":{},"test":{},"entries":{},"equity":{}}}"#,r[start-1].time,r[start].time,end-start,entries,books[0].points[fold+1]));
    }
    let summaries=books.iter().zip(["Dinâmica filtrada","Saída em 4 h","Comprar e manter","Stop móvel","Stop por ATR","Dinâmica 0.4","Só regime","Regime + 0,5 ATR","Só 1 ATR","Previsão 24 h","24 h filtrada","Tendência 7 dias","Rompimento 7 dias","Reversão 24 h","Impulso curto","Recuperação curta","Seletor adaptativo curto","Seletor com confirmação"]).map(|(b,name)|b.summary(name)).collect::<Vec<_>>();
    let cycles=crate::cycles::analyze(r,mid,c)?;
    let season=crate::season::analyze(r,mid,c)?;
    let comparisons=books[1..].iter().map(|b|format!("[{}]",b.trades.join(","))).collect::<Vec<_>>().join(",");
    Ok(format!(r#"{{"version":"0.9.4","cycles":{cycles},"season":{season},"selector_audit":[{}],"decision_audit":[{}],"comparison_ledgers":[{}],"mode":"dynamic","initial":{},"candles":{},"step_ms":{},"flow":{},"first_test":{},"last_test":{},"positive_4h":{},"folds":[{}],"results":[{}],"ledger":[{}],"missed":[{}],"settings":{{"fraction":{},"fee":{},"slippage":{},"min_order":{},"max_drawdown":{}}}}}"# ,selector_rows.join(","),audit_rows.join(","),comparisons,c.capital,r.len(),step,r[0].flow.is_some(),r[mid].time,r.last().unwrap().time,positive,folds.join(","),summaries.join(","),books[0].trades.join(","),missed.join(","),c.fraction,c.fee,c.slippage,c.min_order,c.max_drawdown))
}

#[cfg(test)]
mod tests{
 use super::*;
 use crate::data::synthetic;
 #[test]
 fn audit_keeps_losses_flats_and_unfinished_windows_separate() {
    let mut a = DecisionAudit::default();
    a.observe(0.5, Some(0.25));
    a.observe(0.25, Some(-0.625));
    a.observe(0.0, Some(0.0));
    a.observe(1.0, None);
    assert_eq!(a.json(2, "entrada"), r#"{"fold":2,"reason":"entrada","decisions":4,"evaluated":3,"positive":1,"negative":1,"flat":1,"incomplete":1,"mean_net_4h":-0.125,"mean_estimate":0.25,"mae_model":0.375,"mae_zero":0.2916666666666667}"#);
 }

 #[test]
 fn empty_audit_does_not_claim_zero_profit() {
    let mut a = DecisionAudit::default();
    a.observe(0.5, None);
    assert!(a.json(4, "entrada").contains(r#""mean_net_4h":null,"mean_estimate":null"#));
 }

 #[test]
 fn flat_prices_show_costs_and_complete_denominators() {
    for (step, evaluated, incomplete) in [(900_000u64, 60, 15), (300_000, 28, 47)] {
        let mut bars = synthetic(600);
        for (i, b) in bars.iter_mut().enumerate() {
            b.time = i as u64 * step;
            b.open = 100.0;
            b.close = 100.0;
            b.high = 100.0;
            b.low = 100.0;
        }
        let report = run(&bars, Config::default()).unwrap();
        assert_eq!(report.matches(r#""decisions":75,"evaluated":"#).count(), 4);
        assert!(report.contains(&format!(
            r#""evaluated":{},"positive":0,"negative":{},"flat":0,"incomplete":{}"#,
            evaluated, evaluated, incomplete
        )));
        assert!(report.contains(r#""positive_4h":0"#));
        assert!(report.contains(r#""missed":[]"#));
    }
 }
 #[test]
 fn reserve_final_days_without_underflow_or_short_training() {
    for (step, per_day) in [(900_000u64, 96usize), (300_000, 288)] {
        let mut r = synthetic(300 + per_day);
        for (i, b) in r.iter_mut().enumerate() {
            b.time = i as u64 * step;
        }
        let c = Config::default();
        let report = run_window(&r, c, Some(1)).unwrap();
        assert!(report.contains(&format!(r#""first_test":{},"#, r[300].time)));
        assert_eq!(report.matches(&format!(r#""test":{},"#, per_day / 4)).count(), 4);
        assert_eq!(report.split("\"results\":").last().unwrap().matches(r#""name":"#).count(), 18);
        assert!(run_window(&r[1..], c, Some(1)).is_err());
        for bad in [0, 2, usize::MAX] {
            assert!(run_window(&r, c, Some(bad)).is_err());
        }
    }
 }

 #[test]
 fn isolate_regime_and_atr_with_shared_dynamic_exit() {
    let mut r = synthetic(100);
    for (i, b) in r.iter_mut().enumerate() {
        b.open = 100.0 + i as f64;
        b.close = b.open;
        b.high = b.open + 0.1;
        b.low = b.open - 0.1;
    }
    let c = Config::default();
    let risk = context(&r, 30, 4).risk;
    for (mode, threshold) in [(6, 0.01), (7, 0.5), (8, 1.0)] {
        let mut b = Account::new(c.capital);
        assert_ne!(b.step(&r, 30, 4, 0.0, 0.01, mode, c), "entrada");
        if mode != 6 {
            assert_ne!(b.step(&r, 30, 4, (threshold - 0.01) * risk, 0.01, mode, c), "entrada");
        }
        assert_eq!(b.step(&r, 30, 4, threshold * risk, 0.01, mode, c), "entrada");
        assert_eq!(b.step(&r, 31, 4, risk, -0.01, mode, c), "saída nesta abertura");
    }
    r.reverse();
    assert_eq!(context(&r, 30, 4).regime, "baixa");
    for mode in [0, 6, 7, 8] {
        let mut b = Account::new(c.capital);
        let decision = b.step(&r, 30, 4, 0.1, 0.01, mode, c);
        assert_eq!(decision, if mode == 8 { "entrada" } else { "regime desfavorável" });
    }
 }

 #[test]
 fn daily_holds_beyond_four_hours_and_uses_only_past_targets(){
    let mut r=synthetic(700);
    let c=Config::default();
    for mode in [9,10]{
        let mut b=Account::new(c.capital);
        assert_eq!(b.step(&r,1,4,0.02,-0.1,mode,c),"entrada");
        for i in 2..97{assert_eq!(b.step(&r,i,4,-0.01,-0.1,mode,c),"posição aberta");}
        assert_eq!(b.step(&r,97,4,-0.01,-0.1,mode,c),"saída nesta abertura");
        assert_eq!(b.duration,96);
    }
    let x:Vec<_>=(0..700).map(|i|if i<17{[0.0;D]}else{inputs(&r,i,4)}).collect();
    let w=fit(&x,&r,17,350,96);
    r[350].close*=3.0;
    assert_eq!(w,fit(&x,&r,17,350,96));
 }
 #[test]
 fn rules_use_prior_bars_and_wait_for_history() {
    let mut r = synthetic(900);
    for (i, b) in r.iter_mut().enumerate() {
        b.time = i as u64 * 900_000;
        b.open = 100.0;
        b.close = 100.0;
        b.high = 101.0;
        b.low = 99.0;
    }
    let c = Config::default();
    let t = 8 * 96;
    r[t-1].close = 102.0;
    r[t-1].high = 103.0;
    r[t].close = 98.0;
    r[t].low = 97.0;
    let rules = price_rules(&r, 4, c);
    assert!(rules[..=672].iter().all(|row| !row[0].enter && !row[1].enter));
    assert!(rules[t][0].enter && rules[t][1].enter);
    assert!(rules[t+1][0].exit.is_none());
    assert!(rules[t+1][1].exit.is_some() && rules[t+1][2].enter);
    assert!(rules[t+2][2].exit.is_some());
    assert!(rules[t+96][0].exit.is_some());
    r[t-1].close = 100.1;
    assert!(!price_rules(&r, 4, c)[t][0].enter);
 }

 #[test]
 fn unmodeled_trades_have_costs_null_forecasts_and_risk_limits() {
    let mut r = synthetic(800);
    let c = Config::default();
    let buy = Rule { enter: true, exit: None };
    for timed in [true, false] {
        let mut b = Account::new(100.0);
        r[196].open = r[100].open;
        assert_eq!(b.price_step(&r, 100, 4, buy, timed, c), "entrada");
        assert_eq!(b.price_step(&r, 195, 4, buy, timed, c), "posição aberta");
        if !timed { b.mark(80.0, c); }
        assert_eq!(b.price_step(&r, 196, 4, buy, timed, c), "saída nesta abertura");
        assert!((b.cash - (100.0 + 10.0 * net(1.0, c))).abs() < 1e-9);
        assert!(b.trades[0].contains(r#""entry_estimate":null"#));
        assert!(b.trades[0].contains(r#""reward_risk":null"#));
        if !timed { assert_eq!(b.price_step(&r, 197, 4, buy, timed, c), "limite de perda"); }
    }
 }
 #[test]
 fn fast_signals_use_closed_bars_and_scale_with_range() {
    let mut r = synthetic(120);
    for b in &mut r {
        b.open = 100.0; b.close = 100.0; b.low = 99.0; b.high = 101.0;
        b.volume = 10.0; b.flow = Some((6.0, 10));
    }
    let c = Config::default();
    r[59].close = 102.0; r[59].high = 102.0;
    let s = fast_setups(&r, 60, 60, c);
    assert_eq!(s[0].unwrap().signal, "impulso");
    assert!(s[2].unwrap().scale < 1.0);
    r[60].close = 1.0;
    assert_eq!(fast_setups(&r, 60, 60, c), s);
    r[59].flow = Some((3.0, 10));
    assert!(fast_setups(&r, 60, 60, c)[0].is_err());
    r[59].flow = None;
    r[58].close = 97.0; r[58].low = 97.0;
    r[59].open = 97.0; r[59].low = 97.0; r[59].close = 99.0; r[59].high = 99.0;
    assert_eq!(fast_setups(&r, 60, 60, c)[2].unwrap().signal, "recuperação");
    r[0].open = 120.0; r[0].high = 120.0;
    assert_eq!(fast_setups(&r, 60, 60, c)[2], Err("baixa forte em 1 h"));
 }
 #[test]
 fn fast_exits_use_open_after_trigger_and_cap_duration() {
    let mut r = synthetic(600);
    let c = Config::default();
    let plan = Ok(FastPlan {signal:"impulso", reason:"teste", target:0.01, stop:-0.01, scale:0.8});
    for h in [4, 12, 60] {
        for (price, reason) in [(100.0,"prazo de 15 min"), (102.0,"alvo líquido"), (98.0,"stop líquido")] {
            let mut b = Account::new(100.0);
            r[300].open = 100.0;
            b.fast_step(&r, 300, h, plan, c);
            let n = if price == 100.0 { h/4 } else { 1 };
            for k in 1..=n {
                r[299+k].close = price;
                r[300+k].open = 99.0;
                let action = b.fast_step(&r, 300+k, h, plan, c);
                assert_eq!(action, if k == n {reason} else {"posição aberta"});
            }
            assert!((b.cash - (100.0 + 8.0*net(0.99,c))).abs() < 1e-9);
            assert!(b.trades[0].contains(r#""entry_signal":"impulso""#));
        }
    }
 }
 #[test]
 fn one_minute_requires_complete_training_targets() {
    let mut r = synthetic(1160);
    for (i,b) in r.iter_mut().enumerate() { b.time = i as u64 * 60_000; }
    assert!(run(&r[..1159], Config::default()).is_err());
    let report = run(&r, Config::default()).unwrap();
    assert!(report.contains(r#""selector_audit":["#));
    assert_eq!(fit(&[], &[], 241, 300, 1440), [0.0; D]);
 }
 #[test]
 fn confirmation_needs_two_positive_blocks_and_excludes_current_open(){
    let p=FastPlan {signal:"impulso",reason:"teste",target:0.01,stop:-0.01,scale:1.0};
    let mut e=Evidence::default();
    e.samples.extend([0.01;39]);
    assert!(e.approve(p).is_err());
    let mut r=synthetic(10);
    r[1].open=100.;r[1].close=102.;r[2].open=102.;
    e.observe(&r,1,60,Config::default(),Ok(p));
    assert!(e.approve(p).is_err());
    e.observe(&r,2,60,Config::default(),Ok(p));
    assert!(e.approve(p).is_ok());
    e.samples[0]=-0.5;
    assert!(e.approve(p).is_err());
    e.samples[0]=0.01;e.samples[30]=-0.5;
    assert!(e.approve(p).is_err());
 }
 #[test]fn no_future(){
    let mut r=synthetic(700);
    let x:Vec<_>=(0..700).map(|i|if i<17{[0.0;D]}else{inputs(&r,i,4)}).collect();
    let w=fit(&x,&r,17,350,16);
    r[350].close*=3.0;
    assert_eq!(x[350],inputs(&r,350,4));assert_eq!(w,fit(&x,&r,17,350,16));
 }
 #[test]fn exit_and_costs(){
    let mut r=synthetic(700);r[2].open=r[1].open;
    let c=Config::default();let mut b=Account::new(100.0);
    assert_eq!(b.step(&r,1,4,0.01,0.1,0,c),"entrada");
    b.step(&r,2,4,0.01,-0.01,0,c);
    assert!(b.cash<100.0&&b.position.is_none());assert_eq!(b.duration,1);
 }
 #[test]fn holds_until_cap(){
    let r=synthetic(700);let c=Config::default();let mut b=Account::new(100.0);
    for i in 1..=17 {b.step(&r,i,4,0.01,0.1,0,c);}
    assert_eq!(b.duration,16);assert_eq!(b.trades.len(),1);
 }
}

#[cfg(test)]
mod regimes {
 use super::*;
 use crate::data::synthetic;
 #[test] fn regime_only_uses_closed_bars(){
    let mut r=synthetic(100);
    for (i,x) in r.iter_mut().enumerate(){x.close=100.0+i as f64;x.low=x.close-0.1;x.high=x.close+0.1;}
    assert_eq!(context(&r,30,4).regime,"alta");
    r[30].close=1.0;
    assert_eq!(context(&r,30,4).regime,"alta");
    for (i,x) in r.iter_mut().enumerate(){x.close=200.0-i as f64;x.low=x.close-0.1;x.high=x.close+0.1;}
    assert_eq!(context(&r,30,4).regime,"baixa");
    r[29].close+=6.0; r[29].high=r[29].close;
    assert_eq!(context(&r,30,4).regime,"reversão de alta");
 }
 #[test] fn stops_execute_after_observation(){
    for mode in [3,4]{
        let mut r=synthetic(100);
        let c=Config::default();let mut b=Account::new(100.0);
        assert_eq!(b.step(&r,30,4,0.03,0.01,mode,c),"entrada");
        r[30].close=r[30].open*0.8;
        r[31].open=r[30].open*0.85;
        b.step(&r,31,4,0.03,0.01,mode,c);
        assert!(b.position.is_none());assert_eq!(b.duration,1);
        assert!((b.cash-(100.0+10.0*net(0.85,c))).abs()<1e-8);
    }
 }
}
