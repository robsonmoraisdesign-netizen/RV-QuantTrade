//! Chronological walk-forward: train, validate policy, then test on unseen candles.
use crate::{backtest::{Config,net_return}, data::{Candle,validate_spacing}, indicators::{features,WARMUP}, models::{Models,Prediction,Sample,N_MODELS,NAMES}};

pub const MAX_CANDLES: usize = 15000;
const FOLDS: usize = 4;
#[derive(Clone, Copy)]
struct Obs { target: f64, prediction: [Prediction;N_MODELS] }
#[derive(Clone, Debug)]
pub struct Stats {
    pub name: String, pub equity: f64, pub peak: f64, pub drawdown: f64,
    pub trades: usize, pub wins: usize, pub gross_gain: f64, pub gross_loss: f64,
    pub halted: bool, pub signals: usize, pub correct_signals: usize, pub positive_targets: usize,
    pub brier_sum: f64, pub brier_count: usize, pub points: Vec<f64>,
}
impl Stats {
    fn new(name:&str, capital:f64)->Self {Self{name:name.into(),equity:capital,peak:capital,drawdown:0.0,trades:0,wins:0,gross_gain:0.0,gross_loss:0.0,halted:false,signals:0,correct_signals:0,positive_targets:0,brier_sum:0.0,brier_count:0,points:vec![capital]}}
    fn step(&mut self, signal:bool, target:f64, p:Option<f64>, cfg:Config) {
        if target>0.0 {self.positive_targets+=1;}
        if let Some(v)=p{self.brier_sum+=(v-if target>0.0{1.0}else{0.0}).powi(2);self.brier_count+=1;}
        if signal {self.signals+=1;if target>0.0{self.correct_signals+=1;}}
        let stake=self.equity*cfg.fraction;
        if !signal || self.halted || stake<cfg.min_order {return;}
        let pnl=stake*target; self.equity+=pnl; self.trades+=1;
        if pnl>0.0 {self.wins+=1;self.gross_gain+=pnl;} else {self.gross_loss-=pnl;}
        self.peak=self.peak.max(self.equity);
        self.drawdown=self.drawdown.max(1.0-self.equity/self.peak);
        self.halted=self.drawdown>=cfg.max_drawdown;
    }
    pub fn precision(&self)->Option<f64>{(self.signals>0).then(||self.correct_signals as f64/self.signals as f64)}
    pub fn recall(&self)->Option<f64>{(self.positive_targets>0).then(||self.correct_signals as f64/self.positive_targets as f64)}
    pub fn profit_factor(&self)->Option<f64>{(self.gross_loss>0.0).then(||self.gross_gain/self.gross_loss)}
    pub fn brier(&self)->Option<f64>{(self.brier_count>0).then(||self.brier_sum/self.brier_count as f64)}
}
#[derive(Clone, Copy, Debug)]
pub struct Policy {pub model:usize,pub threshold: f64}
fn accepts(policy: Option<Policy>, o:&Obs)->bool {
    if let Some(p)=policy {
        let pred=o.prediction[p.model];
        // Ensemble also requires an independently trained positive-return estimate.
        pred.score>=p.threshold && (p.model!=4 || pred.expected>0.0)
    } else {false}
}
fn candidate_thresholds(model:usize)->&'static [f64]{
    if model==1 {&[0.0,0.00025,0.0005,0.001,0.002,0.004]} else {&[0.15,0.25,0.35,0.45,0.55,0.65,0.75]}
}
// Require positive net expectancy even after an extra execution-cost stress.
// Rank validation returns after a drawdown penalty. Cash is always eligible.
fn choose(model:usize, validation:&[Obs], cfg:Config, logs:&mut Vec<String>)->(Option<Policy>, f64){
    let mut best=(None,0.0);
    for &threshold in candidate_thresholds(model) {
        let p=Policy{model,threshold};
        let mut s=Stats::new("",cfg.capital);
        let mut stress=Stats::new("",cfg.capital);
        for o in validation{
            let signal=accepts(Some(p),o);
            s.step(signal,o.target,None,cfg);
            stress.step(signal,(1.0+o.target)*0.9995-1.0,None,cfg);
        }
        let score=stress.equity/cfg.capital-1.0-0.5*s.drawdown;
        let reason=if s.halted||stress.halted{"limite de perda"}
            else if s.signals==0{"sem sinais"}
            else if s.trades==0{"ordem abaixo do mínimo"}
            else if s.trades<10{"menos de 10 operações"}
            else if s.equity<=cfg.capital{"retorno líquido insuficiente"}
            else if stress.equity<=cfg.capital{"custo adicional"}
            else if score<=0.0{"penalidade de drawdown"}
            else{"elegível"};
        if reason=="elegível" && score>best.1 {best=(Some(p),score);}
        logs.push(format!(r#"{{"model":"{}","threshold":{},"signals":{},"trades":{},"net":{},"stressed_net":{},"drawdown":{},"score":{},"reason":"{}"}}"#,NAMES[model],threshold,s.signals,s.trades,s.equity/cfg.capital-1.0,stress.equity/cfg.capital-1.0,s.drawdown,score,reason));
    }
    best
}
pub struct Fold {pub train:usize,pub validation:usize,pub test:usize,pub selected:String,pub threshold:Option<f64>,pub audit:Vec<String>,pub start:u64,pub end:u64,pub delta:f64}
pub struct Research {pub initial:f64,pub folds:Vec<Fold>,pub results:Vec<Stats>,pub candles:usize,pub first_test:u64,pub last_test:u64,pub step:u64,pub ledger:Vec<String>,pub cfg:Config,pub raw_count:usize,pub group:usize,pub reference:f64}

pub fn grouped(rows:&[Candle],cfg:Config,group:usize)->Result<Research,String>{
    if !matches!(group,1|4|16){return Err("Agrupamento inválido".into());}
    if group==1{return run(rows,cfg);}
    validate_spacing(rows)?;
    let bars:Vec<Candle>=rows.chunks_exact(group).map(|chunk|{
        let mut bar=chunk[0];
        for c in &chunk[1..]{bar.high=bar.high.max(c.high);bar.low=bar.low.min(c.low);bar.close=c.close;bar.volume+=c.volume;}
        bar
    }).collect();
    if bars.len()<600{return Err(format!("Após agrupar: {} velas. Selecione pelo menos {} velas originais.",bars.len(),600*group));}
    let mut report=run(&bars,cfg)?;
    report.raw_count=rows.len(); report.group=group;
    Ok(report)
}

fn observations(rows:&[Candle],start:usize,end:usize,models:&Models,cfg:Config)->Vec<Obs>{
    (start..end).map(|i| Obs{target:net_return(rows[i],cfg),prediction:models.predict(&features(rows,i-1).unwrap())}).collect()
}

pub fn run(rows:&[Candle],cfg:Config)->Result<Research,String>{
    cfg.validate()?;validate_spacing(rows)?;
    if rows.len()<600 || rows.len()>MAX_CANDLES{return Err(format!("Research requires 600 to {MAX_CANDLES} closed candles"));}
    let middle=rows.len()/2;
    let size=(rows.len()-middle)/FOLDS;
    let mut names:Vec<&str>=NAMES.to_vec();names.extend(["Selecao walk-forward","Operar sempre","Caixa"]);
    let mut out=Research{initial:cfg.capital,folds:Vec::new(),results:names.iter().map(|n|Stats::new(n,cfg.capital)).collect(),candles:rows.len(),first_test:rows[middle].time,last_test:rows[rows.len()-1].time,step:rows[1].time-rows[0].time,ledger:Vec::new(),cfg,raw_count:rows.len(),group:1,reference:0.0};
    for fold in 0..FOLDS {
        let test_start=middle+fold*size;
        let test_end=if fold+1==FOLDS{rows.len()}else{test_start+size};
        let val_size=(rows.len()/10).max(60);
        let val_start=test_start-val_size;
        let training:Vec<Sample>=(WARMUP+1..val_start).map(|i|(features(rows,i-1).unwrap(),net_return(rows[i],cfg))).collect();
        let models=Models::fit(&training)?;
        let validation=observations(rows,val_start,test_start,&models,cfg);
        let mut chosen=[None;N_MODELS];let mut winner=(None,0.0);let mut audit=Vec::new();
        let before=out.results[N_MODELS].equity;
        let base=training.iter().filter(|r|r.1>0.0).count() as f64/training.len() as f64;
        for i in 0..N_MODELS{
            let (p,value)=choose(i,&validation,cfg,&mut audit);chosen[i]=p;
            if value>winner.1 {winner=(p,value);}
        }
        out.folds.push(Fold{train:training.len(),validation:validation.len(),test:test_end-test_start,
            selected:winner.0.map(|p|NAMES[p.model].to_string()).unwrap_or_else(||"Caixa".into()),
            threshold:winner.0.map(|p|p.threshold),audit,start:rows[test_start].time,end:rows[test_end-1].time,delta:0.0});
        // Test is untouched until model/policy selection is complete.
        let test=observations(rows,test_start,test_end,&models,cfg);
        for (k,o) in test.iter().enumerate() {
            out.reference+=(base-if o.target>0.0{1.0}else{0.0}).powi(2);
            let prior=out.results[N_MODELS].equity;
            let count=out.results[N_MODELS].trades;
            for i in 0..N_MODELS {
                out.results[i].step(accepts(chosen[i],o),o.target,o.prediction[i].probability,cfg);
            }
            out.results[N_MODELS].step(accepts(winner.0,o),o.target,winner.0.and_then(|p|o.prediction[p.model].probability),cfg);
            let selected=&out.results[N_MODELS];
            if selected.trades>count {
                let c=rows[test_start+k];
                let p=winner.0.unwrap();
                let stake=prior*cfg.fraction;
                out.ledger.push(format!(r#"{{"fold":{},"open_time":{},"model":"{}","score":{},"threshold":{},"open":{},"close":{},"stake":{},"cost_impact":{},"pnl":{},"equity":{}}}"#,fold+1,c.time,NAMES[p.model],o.prediction[p.model].score,p.threshold,c.open,c.close,stake,stake*(c.close/c.open-1.0-o.target),stake*o.target,selected.equity));
            }
            out.results[N_MODELS+1].step(true,o.target,None,cfg);
            out.results[N_MODELS+2].step(false,o.target,None,cfg);
        }
        out.folds[fold].delta=out.results[N_MODELS].equity-before;
        for s in &mut out.results {s.points.push(s.equity);}
    }
    out.reference/=(rows.len()-middle) as f64;
    Ok(out)
}
fn option(v:Option<f64>)->String{v.filter(|x|x.is_finite()).map(|x|format!("{x:.8}")).unwrap_or_else(||"null".into())}
impl Research{
    pub fn json(&self)->String{
        let folds:Vec<String>=self.folds.iter().map(|f|format!(r#"{{"train":{},"validation":{},"test":{},"selected":"{}","threshold":{},"start":{},"end":{},"delta":{},"audit":[{}]}}"#,f.train,f.validation,f.test,f.selected,option(f.threshold),f.start,f.end,f.delta,f.audit.join(","))).collect();
        let results:Vec<String>=self.results.iter().map(|s|format!(r#"{{"name":"{}","equity":{:.8},"return":{:.8},"drawdown":{:.8},"trades":{},"wins":{},"signals":{},"positive_targets":{},"correct_signals":{},"brier_count":{},"precision":{},"recall":{},"brier":{},"profit_factor":{},"halted":{},"points":{:?}}}"#,s.name,s.equity,s.equity/self.initial-1.0,s.drawdown,s.trades,s.wins,s.signals,s.positive_targets,s.correct_signals,s.brier_count,option(s.precision()),option(s.recall()),option(s.brier()),option(s.profit_factor()),s.halted,s.points)).collect();
        format!(r#"{{"version":"0.3","raw_count":{},"group":{},"step_ms":{},"base_brier":{},"ledger":[{}],"settings":{{"fraction":{},"min_order":{},"fee":{},"slippage":{},"max_drawdown":{}}},"initial":{},"candles":{},"first_test":{},"last_test":{},"folds":[{}],"results":[{}]}}"#,self.raw_count,self.group,self.step,self.reference,self.ledger.join(","),self.cfg.fraction,self.cfg.min_order,self.cfg.fee,self.cfg.slippage,self.cfg.max_drawdown,self.initial,self.candles,self.first_test,self.last_test,folds.join(","),results.join(","))
    }
}

#[cfg(test)]
mod tests{
    use super::*;use crate::data::synthetic;
    #[test]fn walks_forward(){
        let rows=synthetic(800);let r=run(&rows,Config::default()).unwrap();
        assert_eq!(r.folds.iter().map(|f|f.test).sum::<usize>(),400);
        assert_eq!(r.folds.len(),4);assert_eq!(r.results[7].equity,100.0);
        assert!(r.results.iter().all(|s|s.points.len()==5&&s.equity.is_finite()));
        assert_eq!(r.first_test,rows[400].time);
    }
    #[test]fn future_cannot_change_first_fold(){
        let rows=synthetic(800);let a=run(&rows,Config::default()).unwrap();
        let mut changed=rows.clone();for c in &mut changed[500..]{c.close=c.open;c.high=c.open*1.01;c.low=c.open*0.99;}
        let b=run(&changed,Config::default()).unwrap();assert_eq!(a.folds[0].selected,b.folds[0].selected);
        for i in 0..a.results.len(){assert_eq!(a.results[i].points[1],b.results[i].points[1]);}
    }
}

#[test]
fn audit_and_cash_guard(){
    let pred=Prediction{score:0.9,probability:Some(0.9),expected:0.001};
    let mut samples=vec![Obs{target:0.0001,prediction:[pred;N_MODELS]};20];
    let mut audit=Vec::new();
    assert!(choose(0,&samples,Config::default(),&mut audit).0.is_none());
    assert!(audit[0].contains("custo adicional"));
    for o in &mut samples{o.target=0.01;}
    assert!(choose(0,&samples,Config::default(),&mut audit).0.is_some());
}
#[test]
fn grouped_window(){
    let rows=crate::data::synthetic(2403);
    let r=grouped(&rows,Config::default(),4).unwrap();
    assert_eq!(r.candles,600);assert_eq!(r.first_test,rows[1200].time);
    assert_eq!(r.ledger.len(),r.results[N_MODELS].trades);
    assert!(r.folds.iter().all(|f|f.audit.len()==34));
}
