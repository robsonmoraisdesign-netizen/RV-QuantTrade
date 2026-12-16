//! A transparent logistic-regression baseline, fitted only on training observations.
use crate::indicators::{Features, N_FEATURES};

#[derive(Debug)]
pub struct Model {
    mean: Features,
    scale: Features,
    weights: Features,
    bias: f64,
}

fn sigmoid(x: f64) -> f64 { 1.0 / (1.0 + (-x.clamp(-35.0, 35.0)).exp()) }

impl Model {
    pub fn fit(samples: &[(Features, bool)]) -> Result<Self, String> {
        if samples.len() < 50 { return Err("Insufficient training samples (minimum 50)".into()); }
        let positive = samples.iter().filter(|(_, y)| *y).count();
        if positive == 0 || positive == samples.len() {
            return Err("Training data must contain both profitable and unprofitable targets".into());
        }
        let n = samples.len() as f64;
        let mut mean = [0.0; N_FEATURES];
        let mut scale = [0.0; N_FEATURES];
        for (x, _) in samples {
            for j in 0..N_FEATURES { mean[j] += x[j] / n; }
        }
        for (x, _) in samples {
            for j in 0..N_FEATURES { scale[j] += (x[j] - mean[j]).powi(2) / n; }
        }
        for s in &mut scale { *s = s.sqrt().max(1e-8); }
        let mut m = Self { mean, scale, weights: [0.0; N_FEATURES], bias: 0.0 };
        for _ in 0..250 {
            let mut gradient = [0.0; N_FEATURES];
            let mut intercept = 0.0;
            for (x, y) in samples {
                let z = m.standardize(x);
                let error = m.predict(x) - if *y { 1.0 } else { 0.0 };
                intercept += error;
                for j in 0..N_FEATURES { gradient[j] += error * z[j]; }
            }
            m.bias -= 0.1 * intercept / n;
            for j in 0..N_FEATURES {
                m.weights[j] -= 0.1 * (gradient[j] / n + 0.01 * m.weights[j]);
            }
        }
        Ok(m)
    }

    fn standardize(&self, x: &Features) -> Features {
        std::array::from_fn(|j| ((x[j] - self.mean[j]) / self.scale[j]).clamp(-10.0, 10.0))
    }

    pub fn predict(&self, x: &Features) -> f64 {
        let z = self.standardize(x);
        sigmoid(self.bias + self.weights.iter().zip(z.iter()).map(|(w, v)| w * v).sum::<f64>())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn separates_simple_samples() {
        let samples: Vec<_> = (0..100).map(|i| {
            let mut x = [0.0; N_FEATURES];
            x[0] = i as f64 - 50.0;
            (x, i >= 50)
        }).collect();
        let m = Model::fit(&samples).unwrap();
        assert!(m.predict(&samples[0].0) < 0.5);
        assert!(m.predict(&samples[99].0) > 0.5);
    }
}
