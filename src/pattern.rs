//! Exploratory calendar diagnostics for one series. All changes are gross.
//! Fixed UTC-3. Complete periods crossing the training cut are excluded.
use crate::data::Candle;

const HOUR: u64 = 3_600_000;
const EMPTY: &str = r#"{"rows":[],"volume":{"high":[0,null,null],"low":[0,null,null]}}"#;

#[derive(Clone, Copy, Default)]
struct Stat {
    n: usize,
    up: usize,
    down: usize,
    mean: f64,
}
impl Stat {
    fn add(&mut self, ret: f64) {
        self.n += 1;
        self.up += usize::from(ret > 0.0);
        self.down += usize::from(ret < 0.0);
        self.mean += (ret - self.mean) / self.n as f64;
    }
    fn count(self, up: bool) -> usize { if up {self.up} else {self.down} }
    fn freq(self, up: bool) -> f64 { self.count(up) as f64 / self.n as f64 }
    fn values(self) -> String {
        if self.n==0 {return "[0,null,null]".into();}
        format!("[{},{},{}]",self.n,num(self.freq(true)),num(self.mean))
    }
}

fn num(v:f64)->String {
    if !v.is_finite() {return "null".into();}
    if v.abs()>=100.0 || (v!=0.0 && v.abs()<0.00001) {return format!("{v:.4e}");}
    let mut s=format!("{v:.6}");
    while s.ends_with('0') {s.pop();}
    if s.ends_with('.') {s.pop();}
    s
}

// One-sided Hoeffding bound for the difference between a group and all
// remaining observations of the same granularity. Independence is an
// assumption, not a property guaranteed by market data. Family per series:
// (7 weekdays + 24 hours + 168 slots) x 2 directions x 2 samples.
fn excess(groups:&[[Stat;2]], idx:usize, sample:usize, up:bool)->bool {
    let a=groups[idx][sample];
    let n=groups.iter().map(|x|x[sample].n).sum::<usize>()-a.n;
    if a.n==0 || n==0 {return false;}
    let other=groups.iter().map(|x|x[sample].count(up)).sum::<usize>()-a.count(up);
    let delta=a.freq(up)-other as f64/n as f64;
    delta>0.0 && 2.0*delta*delta/(1.0/a.n as f64+1.0/n as f64) >= (796.0_f64/0.05).ln()
}

fn extremes(groups:&[[Stat;2]], name:&str, rows:&mut Vec<String>) {
    for up in [true,false] {
        // Tie-break by larger training sample, then calendar index.
        let Some((idx,pair))=groups.iter().enumerate().filter(|(_,x)|x[0].n>0)
            .max_by(|(i,a),(j,b)|{
                let (x,y)=(a[0],b[0]);
                (x.count(up) as u128*y.n as u128).cmp(&(y.count(up) as u128*x.n as u128))
                    .then(x.n.cmp(&y.n)).then(if up {j.cmp(i)} else {i.cmp(j)})
            }) else {continue;};
        let [train,test]=*pair;
        let (day,hour)=match groups.len(){
            7=>(idx as i32,-1),24=>(-1,idx as i32),_=>((idx/24) as i32,(idx%24) as i32),
        };
        let strong=excess(groups,idx,0,up) && excess(groups,idx,1,up);
        let direction=if up {"alta"} else {"baixa"};
        let test_mean=if test.n>0 {num(test.mean)} else {"null".into()};
        rows.push(format!(r#"{{"kind":"{name} {direction}","day":{day},"hour":{hour},"train_n":{},"test_n":{},"train_up":{},"test_up":{},"train_mean":{},"test_mean":{},"strong":{strong}}}"#,
            train.n,test.n,num(train.freq(true)),num(test.freq(true)),num(train.mean),test_mean));
    }
}

pub fn analyze(r:&[Candle],first:usize)->String {
    if r.len()<2 || first==0 || first>r.len() {return EMPTY.into();}
    let step=r[1].time.saturating_sub(r[0].time);
    if step==0 || HOUR%step!=0 || r[0].time%step!=0 {return EMPTY.into();}
    let h=(HOUR/step) as usize;
    let mut days=[[Stat::default();2];7];
    let mut hours=[[Stat::default();2];24];
    let mut slots=[[Stat::default();2];168];
    let mut volume=[Stat::default();2];
    let mut vols=Vec::<f64>::new();
    let offset=(((HOUR-r[0].time%HOUR)%HOUR)/step) as usize;
    if offset>=r.len(){return EMPTY.into();}
    for (t,chunk) in r[offset..].chunks_exact(h).enumerate() {
        let i=offset+t*h;
        let slot=((chunk[0].time/HOUR+69)%168) as usize;
        let day=slot/24;
        let hour=slot%24;
        let sample=usize::from(i>=first);
        let ret=chunk[h-1].close/chunk[0].open-1.0;
        if ret.is_finite() && (i>=first || i+h<=first) {
            hours[hour][sample].add(ret);
            slots[slot][sample].add(ret);
            if sample==1 && t>=25 {
                let reference=vols[t-25..t-1].iter().sum::<f64>()/24.0;
                if reference.is_finite() && vols[t-1].is_finite() {
                    volume[usize::from(vols[t-1]>reference)].add(ret);
                }
            }
        }
        vols.push(chunk.iter().map(|c|c.volume).sum());
        let end=i+24*h;
        if hour==0 && end<=r.len() && (i>=first || end<=first) {
            let change=r[end-1].close/chunk[0].open-1.0;
            if change.is_finite() {days[day][sample].add(change);}
        }
    }
    let mut rows=Vec::new();
    extremes(&days,"dia",&mut rows);
    extremes(&hours,"hora",&mut rows);
    extremes(&slots,"faixa",&mut rows);
    format!(r#"{{"rows":[{}],"volume":{{"high":{},"low":{}}}}}"#,
        rows.join(","),volume[1].values(),volume[0].values())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::synthetic;

    #[test]
    fn local_clock_and_frozen_selection() {
        let mut r=synthetic(28*96);
        for v in &mut r {
            v.open=100.0;
            v.close=if (v.time/HOUR+69)%168==0 {101.0} else {99.0};
            v.volume=1.0;
        }
        let first=14*96;
        let a=analyze(&r,first);
        assert!(a.contains(r#""kind":"faixa alta","day":0,"hour":0,"train_n":2,"test_n":2,"train_up":1,"test_up":1"#));
        assert!(a.contains(r#""low":[336,"#));
        for v in &mut r[first..] {v.close=98.0;}
        let b=analyze(&r,first);
        assert!(b.contains(r#""kind":"faixa alta","day":0,"hour":0,"train_n":2,"test_n":2,"train_up":1,"test_up":0"#));
        assert!(a.len()<=1500 && b.len()<=1500);
    }

    #[test]
    fn no_partial_samples_or_invalid_numbers() {
        let r=synthetic(30*96);
        assert_eq!(analyze(&[],0),EMPTY);
        assert_eq!(analyze(&r[..5],2),EMPTY);
        let s=analyze(&r,r.len());
        assert!(s.contains(r#""test_up":null"#));
        assert!(!s.contains("NaN") && s.len()<=1500);
    }

    #[test]
    fn corrected_excess_needs_evidence() {
        let mut groups=[[Stat::default();2];2];
        for _ in 0..5 {groups[0][0].add(0.01);groups[1][0].add(-0.01);}
        assert!(!excess(&groups,0,0,true));
        for _ in 0..100 {groups[0][0].add(0.01);groups[1][0].add(-0.01);}
        assert!(excess(&groups,0,0,true));
        assert!(!excess(&groups,0,1,true));
    }
}
