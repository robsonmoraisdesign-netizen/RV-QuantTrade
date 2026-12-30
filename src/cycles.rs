// Independent Spot simulations. Signals may use completed bars only.
use crate::{backtest::Config,data::Candle};
const H:u64=3_600_000;
const DAY:u64=24*H;
const NAMES:[&str;6]=["Manter","Tendência 7/28","Rompimento 20/10","Recuperação","Agenda 24 h","Agenda + volume"];
fn stats(eq:&[f64],offset:usize,width:usize)->String{
    let mut returns=Vec::new();
    let mut i=offset;
    while i+width<eq.len(){ returns.push(eq[i+width]/eq[i]-1.0);i+=width; }
    let last=if eq.len()>width {(eq[eq.len()-1]/eq[eq.len()-1-width]-1.0).to_string()}else{"null".into()};
    let n=returns.len();
    let positive=returns.iter().filter(|&&v|v>0.0).count();
    let negative=returns.iter().filter(|&&v|v<0.0).count();
    let mean=returns.iter().sum::<f64>()/n.max(1) as f64;
    returns.sort_by(f64::total_cmp);
    let median=if n==0 {0.0}else{(returns[n/2]+returns[(n-1)/2])/2.0};
    let best=returns.last().copied().unwrap_or(0.0);
    let worst=returns.first().copied().unwrap_or(0.0);
    format!(r#"{{"n":{n},"mean":{mean},"median":{median},"best":{best},"worst":{worst},"positive":{positive},"negative":{negative},"last":{last}}}"#)
}
// Require the 24 h return to be positive after costs in both prior eight-week blocks.
// Each observation starts at the same local weekday and hour. No overlapping labels.
fn calendar(r:&[Candle],i:usize,week:usize,k:f64)->bool{
    if i<16*week{return false;}
    [1usize,9].iter().all(|&from|{
        let mut sum=0.0;
        let mut wins=0;
        for j in from..from+8 {
            let a=i-j*week;
            let y=k*r[a+week/7-1].close/r[a].open-1.0;
            sum+=y;
            wins+=usize::from(y>0.0);
        }
        sum>0.0 && wins>=5
    })
}
fn flow(r:&[Candle],i:usize,h:usize)->bool{
    if i<8*168*h+h{return false;}
    let vol=|end:usize|r[end-h..end].iter().map(|x|x.volume).sum::<f64>();
    let normal=(1..=8).map(|j|vol(i-j*168*h)).sum::<f64>()/8.0;
    normal>0.0 && vol(i)>1.5*normal && r[i-1].close>r[i-h].open
}
fn target(r:&[Candle],i:usize,h:usize,mode:usize,entry:Option<usize>,k:f64)->bool{
    if mode==0{return true;}
    let d=24*h;
    let held=entry.is_some();
    if r[i].time%H!=0 || i==0{return held;}
    let close=r[i-1].close;
    match mode {
        1|2=>{
            if r[i].time%DAY!=3*H || i<28*d{return held;}
            let lag=|j:usize|r[i-1-j*d].close;
            if mode==1{
                let mean=|n:usize|(0..n).map(lag).sum::<f64>()/n as f64;
                let ratio=mean(7)/mean(28);
                if held {ratio>=0.99}else{ratio>1.01}
            }else if held {(1..=10).all(|j|close>=lag(j))}
            else {(1..=20).all(|j|close>lag(j))}
        }
        _=>{
            if let Some(start)=entry{return i-start<d;}
            if mode==3{
                i>=d && close/r[i-d].open<0.98 && flow(r,i,h)
            }else{
                calendar(r,i,7*d,k) && (mode==4 || flow(r,i,h))
            }
        }
    }
}
pub fn analyze(r:&[Candle],first:usize,c:Config)->Result<String,String>{
    let step=r[1].time-r[0].time;
    if first>=r.len()||r[0].time%step!=0{return Ok("null".into());}
    let h=(H/step) as usize;
    let offset=(((DAY+3*H-r[first].time%DAY)%DAY)/step) as usize;
    let k=(1.0-c.fee).powi(2)*(1.0-c.slippage)/(1.0+c.slippage);
    let mut accounts=vec![];
    for (mode,name) in NAMES.iter().enumerate(){
        let mut eq=vec![c.capital];
        let mut cash=c.capital;
        let mut peak=c.capital;
        let mut entry:Option<usize>=None;
        let mut stake=0.0;
        let (mut dd,mut costs,mut trades,mut wins)=(0.0_f64,0.0,0usize,0usize);
        for i in first..r.len(){
            let keep=target(r,i,h,mode,entry,k);
            if let Some(start)=entry {
                if !keep {
                    let gross=r[i].open/r[start].open;
                    cash+=stake*(k*gross-1.0);
                    costs+=stake*gross*(1.0-k);
                    wins+=usize::from(k*gross>1.0);
                    entry=None;
                }
            }else if keep && dd<c.max_drawdown && cash*c.fraction>=c.min_order{
                stake=cash*c.fraction;
                entry=Some(i);
                trades+=1;
            }
            let mut mark=cash;
            if let Some(start)=entry{
                let gross=r[i].close/r[start].open;
                mark+=stake*(k*gross-1.0);
                if i+1==r.len(){
                    costs+=stake*gross*(1.0-k);
                    wins+=usize::from(k*gross>1.0);
                }
            }
            if !mark.is_finite()||mark<=0.0||!costs.is_finite(){return Err("Saldo de ciclos inválido".into());}
            peak=peak.max(mark);
            dd=dd.max(1.0-mark/peak);
            eq.push(mark);
        }
        let end=eq.last().unwrap();
        let d=stats(&eq,offset,24*h);
        let w=stats(&eq,offset,168*h);
        accounts.push(format!(r#"{{"name":"{name}","end":{end},"trades":{trades},"wins":{wins},"costs":{costs},"dd":{dd},"d":{d},"w":{w}}}"#));
    }
    let patterns=crate::pattern::analyze(r,first);
    Ok(format!(r#"{{"patterns":{patterns},"accounts":[{}]}}"#,accounts.join(",")))
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn disjoint_windows_include_idle_and_partial_tail(){
        let s=stats(&[80.,100.,110.,120.,125.,120.,132.],1,2);
        assert!(s.contains("\"n\":2,")&&s.contains("\"positive\":1,")&&s.contains("\"negative\":0,"));
        assert!(stats(&[100.],0,2).contains("\"last\":null"));
    }
    #[test]
    fn two_blocks_required_no_future(){
        let n=16*168*4;
        let mut r=crate::data::synthetic(n+100);
        for v in &mut r{v.open=100.;v.close=102.;}
        assert!(calendar(&r,n,168*4,0.997));
        for v in &mut r[n..]{v.close=1.;}
        assert!(calendar(&r,n,168*4,0.997));
        r[n-168*4+95].close=5.;
        assert!(!calendar(&r,n,168*4,0.997));
    }
}
