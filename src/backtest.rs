//! One-period, long-only, spot research simulation. No order execution.
use crate::{data::{validate_spacing, Candle}, indicators::{features, WARMUP}, model::Model};

#[derive(Clone, Copy, Debug)]
pub struct Config {
    pub capital: f64,
    pub fraction: f64,
    pub fee: f64,
    pub slippage: f64,
    pub min_order: f64,
    pub confidence: f64,
    pub max_drawdown: f64,
}

impl Default for Config {
    fn default() -> Self {
        Self { capital: 100.0, fraction: 0.10, fee: 0.001, slippage: 0.0005,
            min_order: 5.0, confidence: 0.65, max_drawdown: 0.10 }
    }
}

impl Config {
    pub fn validate(&self) -> Result<(), String> {
        let vals = [self.capital, self.fraction, self.fee, self.slippage,
            self.min_order, self.confidence, self.max_drawdown];
        if !vals.iter().all(|x| x.is_finite()) || self.capital <= 0.0
            || !(0.0 < self.fraction && self.fraction <= 1.0)
            || !(0.0..0.1).contains(&self.fee) || !(0.0..0.1).contains(&self.slippage)
            || self.min_order <= 0.0 || !(0.5..1.0).contains(&self.confidence)
            || !(0.0 < self.max_drawdown && self.max_drawdown <= 1.0) {
            return Err("Invalid simulation configuration".into());
        }
        Ok(())
    }
}

/// Net return on cash spent, including buy/sell fees and adverse execution prices.
pub fn net_return(c: Candle, cfg: Config) -> f64 {
    let buy_price = c.open * (1.0 + cfg.slippage);
    let sell_price = c.close * (1.0 - cfg.slippage);
    sell_price / buy_price * (1.0 - cfg.fee).powi(2) - 1.0
}

#[derive(Debug)]
pub struct Trade {
    pub time: u64,
    pub confidence: f64,
    pub stake: f64,
    pub net_return: f64,
    pub pnl: f64,
    pub equity: f64,
}

#[derive(Debug)]
pub struct Report {
    pub train_samples: usize,
    pub test_samples: usize,
    pub brier_score: f64,
    pub accuracy: f64,
    pub initial: f64,
    pub equity: f64,
    pub baseline_equity: f64,
    pub cash_baseline: f64,
    pub max_drawdown: f64,
    pub wins: usize,
    pub halted: bool,
    pub skipped_minimum: usize,
    pub trades: Vec<Trade>,
}

pub fn run(rows: &[Candle], cfg: Config) -> Result<Report, String> {
    cfg.validate()?;
    validate_spacing(rows)?;
    if rows.len() < 150 { return Err("Require at least 150 closed candles".into()); }
    let split = rows.len() * 7 / 10;
    let training = (WARMUP..split - 1).map(|i| {
        (features(rows, i).unwrap(), net_return(rows[i + 1], cfg) > 0.0)
    }).collect::<Vec<_>>();
    let model = Model::fit(&training)?;
    let mut report = Report {
        train_samples: training.len(), test_samples: rows.len() - split,
        brier_score: 0.0, accuracy: 0.0, initial: cfg.capital, equity: cfg.capital,
        baseline_equity: cfg.capital, cash_baseline: cfg.capital, max_drawdown: 0.0,
        wins: 0, halted: false, skipped_minimum: 0, trades: Vec::new(),
    };
    let mut peak = cfg.capital;
    let mut baseline_peak = cfg.capital;
    let mut baseline_halted = false;
    for i in split - 1..rows.len() - 1 {
        let prob = model.predict(&features(rows, i).unwrap());
        let next = rows[i + 1];
        let ret = net_return(next, cfg);
        let label = if ret > 0.0 { 1.0 } else { 0.0 };
        report.brier_score += (prob - label).powi(2);
        if (prob >= 0.5) == (ret > 0.0) { report.accuracy += 1.0; }
        // Always-trade benchmark uses the same costs, sizing, and drawdown guard.
        let base_stake = report.baseline_equity * cfg.fraction;
        if !baseline_halted && base_stake >= cfg.min_order {
            // min_order is a conservative simulated total purchase threshold, not exchange filters.
            report.baseline_equity += base_stake * ret;
            baseline_peak = baseline_peak.max(report.baseline_equity);
            baseline_halted = 1.0 - report.baseline_equity / baseline_peak >= cfg.max_drawdown;
        }
        if report.halted || prob < cfg.confidence { continue; }
        let stake = report.equity * cfg.fraction;
        if stake < cfg.min_order { report.skipped_minimum += 1; continue; }
        let pnl = stake * ret;
        report.equity += pnl;
        if pnl > 0.0 { report.wins += 1; }
        peak = peak.max(report.equity);
        let drawdown = 1.0 - report.equity / peak;
        report.max_drawdown = report.max_drawdown.max(drawdown);
        report.halted = drawdown >= cfg.max_drawdown;
        report.trades.push(Trade { time: next.time, confidence: prob, stake,
            net_return: ret, pnl, equity: report.equity });
    }
    report.brier_score /= report.test_samples as f64;
    report.accuracy /= report.test_samples as f64;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::synthetic;
    #[test]
    fn flat_price_loses_money_after_costs() {
        let c = Candle { time: 0, open: 100.0, close: 100.0, high: 100.0, low: 100.0, volume: 1.0, flow:None };
        assert!(net_return(c, Config::default()) < 0.0);
    }
    #[test]
    fn no_trades_below_minimum() {
        let cfg = Config { min_order: 1000.0, ..Config::default() };
        let report = run(&synthetic(1000), cfg).unwrap();
        assert!(report.trades.is_empty());
        assert_eq!(report.initial, report.equity);
        assert_eq!(report.test_samples, 300);
    }
    #[test]
    fn trades_reconcile() {
        let cfg = Config { confidence: 0.5, ..Config::default() };
        let report = run(&synthetic(1000), cfg).unwrap();
        let pnl: f64 = report.trades.iter().map(|t| t.pnl).sum();
        assert!((report.equity - report.initial - pnl).abs() < 1e-8);
        assert!(report.equity >= 0.0);
        assert!((0.0..=1.0).contains(&report.brier_score));
    }
}
