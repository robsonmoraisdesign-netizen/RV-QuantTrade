//! Small deterministic research models; trained exclusively on past samples.
use crate::{indicators::{Features, N_FEATURES}, model::Model};
pub type Sample = (Features, f64);

fn sigmoid(v: f64) -> f64 { 1.0 / (1.0 + (-v.clamp(-35.0, 35.0)).exp()) }

pub struct Ridge {
    mean: Features, scale: Features, weights: Features, intercept: f64,
}
impl Ridge {
    fn fit(rows: &[Sample]) -> Self {
        let n = rows.len() as f64;
        let mean = std::array::from_fn(|j| rows.iter().map(|r| r.0[j]).sum::<f64>() / n);
        let scale = std::array::from_fn(|j| (rows.iter().map(|r| (r.0[j] - mean[j]).powi(2)).sum::<f64>() / n).sqrt().max(1e-8));
        let mut m = Self { mean, scale, weights: [0.0; N_FEATURES],
            intercept: rows.iter().map(|r| r.1).sum::<f64>() / n };
        for _ in 0..150 {
            let mut g = [0.0; N_FEATURES];
            let mut b = 0.0;
            for (x, y) in rows {
                let z = m.z(x);
                let e = m.predict(x) - y;
                b += e;
                for j in 0..N_FEATURES { g[j] += e * z[j]; }
            }
            m.intercept -= 0.03 * b / n;
            for j in 0..N_FEATURES { m.weights[j] -= 0.03 * (g[j] / n + 0.05 * m.weights[j]); }
        }
        m
    }
    fn z(&self, x: &Features) -> Features {
        std::array::from_fn(|j| ((x[j] - self.mean[j]) / self.scale[j]).clamp(-5.0, 5.0))
    }
    fn predict(&self, x: &Features) -> f64 {
        self.intercept + self.weights.iter().zip(self.z(x)).map(|(a,b)| a*b).sum::<f64>()
    }
}

#[derive(Debug)]
enum Tree { Leaf(f64), Split { feature: usize, threshold: f64, left: Box<Tree>, right: Box<Tree> } }
impl Tree {
    fn predict(&self, x: &Features) -> f64 {
        match self {
            Self::Leaf(v) => *v,
            Self::Split { feature, threshold, left, right } =>
                if x[*feature] <= *threshold { left.predict(x) } else { right.predict(x) },
        }
    }
}
fn random(s: &mut u64) -> u64 { *s = s.wrapping_mul(6364136223846793005).wrapping_add(1); *s >> 32 }

fn tree(rows: &[Sample], ids: &[usize], depth: usize, min_leaf: usize, rng: &mut u64, varied: bool) -> Tree {
    let total: f64 = ids.iter().map(|&i| rows[i].1).sum();
    let avg = total / ids.len() as f64;
    let loss: f64 = ids.iter().map(|&i| (rows[i].1 - avg).powi(2)).sum();
    if depth == 0 || ids.len() < min_leaf * 2 || loss < 1e-12 { return Tree::Leaf(avg); }
    let mut columns: Vec<usize> = (0..N_FEATURES).collect();
    if varied {
        for i in 0..columns.len() { let j = i + random(rng) as usize % (columns.len() - i); columns.swap(i,j); }
        columns.truncate(3);
    }
    let mut best = (loss, 0, 0.0);
    for j in columns {
        let mut sorted = ids.to_vec();
        sorted.sort_by(|&a,&b| rows[a].0[j].total_cmp(&rows[b].0[j]));
        let total_sq: f64 = ids.iter().map(|&i| rows[i].1.powi(2)).sum();
        let (mut lsum, mut lsq) = (0.0, 0.0);
        for k in 1..sorted.len() {
            let y = rows[sorted[k-1]].1;
            lsum += y; lsq += y*y;
            if k < min_leaf || sorted.len()-k < min_leaf {continue;}
            let a = rows[sorted[k-1]].0[j]; let b = rows[sorted[k]].0[j];
            if a >= b { continue; }
            let rsum = total-lsum;
            let sse = lsq - lsum*lsum/k as f64 + (total_sq-lsq) - rsum*rsum/(sorted.len()-k) as f64;
            if sse < best.0 - 1e-10 { best = (sse,j,a); }
        }
    }
    if best.0 >= loss - 1e-10 {return Tree::Leaf(avg);}
    let (left,right): (Vec<_>,Vec<_>) = ids.iter().copied().partition(|&i| rows[i].0[best.1] <= best.2);
    if left.len() < min_leaf || right.len() < min_leaf {return Tree::Leaf(avg);}
    Tree::Split { feature: best.1, threshold: best.2,
        left: Box::new(tree(rows,&left,depth-1,min_leaf,rng,varied)),
        right: Box::new(tree(rows,&right,depth-1,min_leaf,rng,varied)) }
}

struct Forest(Vec<Tree>);
impl Forest {
    fn fit(rows: &[Sample]) -> Self {
        let mut rng = 42;
        let binary: Vec<_> = rows.iter().map(|(x,y)| (*x, if *y > 0.0 {1.0} else {0.0})).collect();
        Self((0..12).map(|_| {
            let ids: Vec<_> = (0..binary.len()).map(|_| (random(&mut rng) as usize) % binary.len()).collect();
            tree(&binary,&ids,4,12,&mut rng,true)
        }).collect())
    }
    fn predict(&self,x:&Features)->f64 { self.0.iter().map(|t|t.predict(x)).sum::<f64>() / self.0.len() as f64 }
}
struct Boost {base:f64, trees:Vec<Tree>}
impl Boost {
    fn fit(rows:&[Sample])->Self {
        let p = (rows.iter().filter(|(_,y)| *y>0.0).count() as f64 / rows.len() as f64).clamp(0.001,0.999);
        let base=(p/(1.0-p)).ln();
        let mut pred=vec![base;rows.len()];
        let mut trees=Vec::new();
        let ids:Vec<usize>=(0..rows.len()).collect();
        let mut rng=91;
        for _ in 0..25 {
            let residuals:Vec<Sample>= rows.iter().zip(&pred).map(|((x,y),v)|(*x,(if *y>0.0 {1.0} else {0.0})-sigmoid(*v))).collect();
            let t=tree(&residuals,&ids,2,12,&mut rng,false);
            for (i,(x,_)) in rows.iter().enumerate(){pred[i]+=0.2*t.predict(x);}
            trees.push(t);
        }
        Self {base,trees}
    }
    fn predict(&self,x:&Features)->f64 {sigmoid(self.base+0.2*self.trees.iter().map(|t|t.predict(x)).sum::<f64>())}
}

pub const N_MODELS: usize = 5;
pub const NAMES: [&str; N_MODELS] = ["Logistica","Ridge (retorno)","Random Forest","Boosting","Ensemble"];
pub struct Models { logistic: Model, ridge: Ridge, forest: Forest, boost: Boost }
#[derive(Clone, Copy)]
pub struct Prediction { pub score: f64, pub probability: Option<f64>, pub expected: f64 }
impl Models {
    pub fn fit(rows:&[Sample])->Result<Self,String>{
        let binary:Vec<_>=rows.iter().map(|(x,y)|(*x,*y>0.0)).collect();
        Ok(Self {logistic:Model::fit(&binary)?,ridge:Ridge::fit(rows),forest:Forest::fit(rows),boost:Boost::fit(rows)})
    }
    pub fn predict(&self,x:&Features)->[Prediction; N_MODELS]{
        let p=self.logistic.predict(x);
        let r=self.ridge.predict(x);
        let f=self.forest.predict(x);
        let b=self.boost.predict(x);
        let e=(p+f+b)/3.0;
        let probabilistic=|prob| Prediction{score:prob,probability:Some(prob),expected:r};
        [probabilistic(p), Prediction{score:r, probability:None,expected:r}, probabilistic(f),probabilistic(b),probabilistic(e)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn models_learn_direction() {
        let rows:Vec<_>=(0..200).map(|i| {let mut x=[0.0;N_FEATURES];x[0]=(i as f64-100.0)/100.0;(x,x[0]*0.01)}).collect();
        let model=Models::fit(&rows).unwrap();
        let a=model.predict(&rows[0].0); let b=model.predict(&rows[199].0);
        for i in 0..N_MODELS { assert!(a[i].score < b[i].score, "{}", NAMES[i]); }
    }
}
