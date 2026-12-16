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
    let short=if h==12 {momentum(1)}else{0.0};
    let range=hour.iter().map(|b| (b.high-b.low)/b.open).sum::<f64>()/h as f64;
    [1.0,short*100.0,momentum(h/4)*100.0,momentum(h)*50.0,momentum(4*h)*25.0,
     imbalance,activity,range*100.0,(c.volume*h as f64/volume.max(1e-12)).ln_1p(),momentum(h).abs()*50.0]
}

// Ridge regression by regularized normal equations, with an unpenalized intercept.
fn fit(x:&[X],r:&[Candle],start:usize,end:usize,horizon:usize)->X {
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
struct Position{index:usize, stake:f64, score:f64}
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
    self.trades.push(format!(r#"{{"open_time":{},"exit_time":{},"bars":{},"open":{},"close":{},"stake":{},"entry_estimate":{},"reason":"{}","cost_impact":{},"pnl":{},"equity":{}}}"#,r[p.index].time,time,i-p.index,r[p.index].open,price,p.stake,p.score,reason,p.stake*(ratio-1.0)-pnl,pnl,self.cash));
 }
 fn step(&mut self,r:&[Candle],i:usize,h:usize,score:f64,short:f64,mode:usize,c:Config)->&'static str{
    if let Some(p)=self.position{
        let age=i-p.index;
        let reason=if self.halted{"limite de perda"}else if mode==1&&age>=4*h{"prazo fixo"}
            else if mode==0&&age>=4*h{"tempo máximo"}
            else if mode==0&&short<0.0{"previsão de 1 h negativa"}
            else{""};
        if !reason.is_empty(){self.close(r,i,r[i].open,r[i].time,reason,c);return "saída nesta abertura";}
        return "posição aberta";
    }
    if self.halted{return "limite de perda";}
    if mode!=2 && score<=0.0{return "estimativa líquida de 4 h insuficiente";}
    let stake=self.cash*c.fraction;
    if stake<c.min_order{return "ordem mínima";}
    self.position=Some(Position{index:i,stake,score});
    "entrada"
 }
 fn summary(&self,name:&str)->String{
    format!(r#"{{"name":"{}","equity":{},"drawdown":{},"trades":{},"wins":{},"bars_held":{},"halted":{},"points":{:?}}}"#,name,self.cash,self.dd,self.trades.len(),self.wins,self.duration,self.halted,self.points)
 }
}

pub fn run(r:&[Candle],c:Config)->Result<String,String>{
    c.validate()?;validate_spacing(r)?;
    if !(600..=350000).contains(&r.len()){return Err("Use entre 600 e 350.000 velas".into());}
    let step=r[1].time-r[0].time;
    let h=match step{300000=>12,900000=>4,_=>return Err("O modo dinâmico usa dados de 5 ou 15 minutos".into())};
    let warm=4*h+1;
    let mut x=vec![[0.0;D];warm];
    x.extend((warm..r.len()).map(|i|inputs(r,i,h)));
    let mut books=[Account::new(c.capital),Account::new(c.capital),Account::new(c.capital)];
    let mut folds=vec![];let mut missed=vec![];let mut positive=0;
    let mid=r.len()/2;
    for fold in 0..4{
        let start=mid+(r.len()-mid)*fold/4;
        let end=mid+(r.len()-mid)*(fold+1)/4;
        let w1=fit(&x,r,warm,start,h);
        let w4=fit(&x,r,warm,start,4*h);
        let mut entries=0;
        for i in start..end {
            let score=net(1.0+dot(x[i],w4),c);
            let short=dot(x[i],w1);
            if !score.is_finite()||!short.is_finite(){return Err("Previsão inválida".into());}
            let mut decision="";
            for (mode,b) in books.iter_mut().enumerate(){
                let action=b.step(r,i,h,score,short,mode,c);
                if mode==0{decision=action;entries+=usize::from(action=="entrada");}
                if let Some(p)=b.position{
                    let mark=b.cash+p.stake*net(r[i].close/r[p.index].open,c);
                    b.mark(mark,c);
                    if i+1==r.len(){b.close(r,i+1,r[i].close,r[i].time+step,"fim dos dados",c);}
                }
            }
            // Ex-post diagnostic only. Overlapping four-hour intervals are not additive.
            if i+4*h<=r.len(){
                let realized=net(r[i+4*h-1].close/r[i].open,c);
                if realized>0.0{
                    positive+=1;
                    if decision!="entrada"{
                        missed.push(format!(r#"{{"time":{},"reason":"{}","estimate":{},"net_4h":{}}}"#,r[i].time,decision,score,realized));
                    }
                }
            }
        }
        for b in &mut books{
            let value=b.position.map_or(b.cash,|p|b.cash+p.stake*net(r[end-1].close/r[p.index].open,c));
            b.points.push(value);
        }
        folds.push(format!(r#"{{"train_end":{},"start":{},"test":{},"entries":{},"equity":{}}}"#,r[start-1].time,r[start].time,end-start,entries,books[0].points[fold+1]));
    }
    let summaries=books.iter().zip(["Saída dinâmica","Saída em 4 h","Comprar e manter"]).map(|(b,name)|b.summary(name)).collect::<Vec<_>>();
    Ok(format!(r#"{{"version":"0.4","mode":"dynamic","initial":{},"candles":{},"step_ms":{},"flow":{},"first_test":{},"last_test":{},"positive_4h":{},"folds":[{}],"results":[{}],"ledger":[{}],"missed":[{}],"settings":{{"fraction":{},"fee":{},"slippage":{},"min_order":{},"max_drawdown":{}}}}}"#,c.capital,r.len(),step,r[0].flow.is_some(),r[mid].time,r.last().unwrap().time,positive,folds.join(","),summaries.join(","),books[0].trades.join(","),missed.join(","),c.fraction,c.fee,c.slippage,c.min_order,c.max_drawdown))
}

#[cfg(test)]
mod tests{
 use super::*;
 use crate::data::synthetic;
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
