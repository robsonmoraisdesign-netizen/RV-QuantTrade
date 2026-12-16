use rv_quanttrade::{backtest::{run, Config}, data::{read_csv, synthetic}};
use std::{env, fs, io::Write, process::ExitCode};

fn main() -> ExitCode {
    match execute() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => { eprintln!("Error: {e}"); ExitCode::FAILURE }
    }
}

fn execute() -> Result<(), String> {
    let mut args = env::args().skip(1);
    let command = args.next().unwrap_or_else(|| "help".into());
    let rows = match command.as_str() {
        "demo" => {
            println!("DEMO: fictional market data. Not evidence of profitability.");
            synthetic(1500)
        },
        "backtest" => read_csv(args.next().ok_or("Provide the input CSV path")?)?,
        "help" | "--help" | "-h" => {
            println!("RV-QuantTrade 0.1 | Research only\n\nCommands:\n  demo\n  backtest <file.csv>\n\nOptions: --capital 100 --fraction 0.10 --fee 0.001 --slippage 0.0005\n         --min-order 5 --confidence 0.65 --max-drawdown 0.10 --report trades.csv");
            return Ok(());
        },
        _ => return Err(format!("Unknown command: {command}")),
    };
    let mut cfg = Config::default();
    let mut report_path = None;
    while let Some(key) = args.next() {
        let value = args.next().ok_or_else(|| format!("Missing value for {key}"))?;
        if key == "--report" { report_path = Some(value); continue; }
        let v: f64 = value.parse().map_err(|_| format!("Invalid value for {key}"))?;
        match key.as_str() {
            "--capital" => cfg.capital = v,
            "--fraction" => cfg.fraction = v,
            "--fee" => cfg.fee = v,
            "--slippage" => cfg.slippage = v,
            "--min-order" => cfg.min_order = v,
            "--confidence" => cfg.confidence = v,
            "--max-drawdown" => cfg.max_drawdown = v,
            _ => return Err(format!("Unknown option: {key}")),
        }
    }
    let report = run(&rows, cfg)?;
    println!("PAPER BACKTEST | quote currency units");
    println!("Training: {} | holdout: {}", report.train_samples, report.test_samples);
    println!("Accuracy: {:.2}% | Brier score: {:.4}", report.accuracy * 100.0, report.brier_score);
    println!("Initial: {:.4} | Final: {:.4} | Net: {:+.2}%",
        report.initial, report.equity, (report.equity / report.initial - 1.0) * 100.0);
    println!("Always-trade benchmark: {:.4} | Cash benchmark: {:.4}",
        report.baseline_equity, report.cash_baseline);
    println!("Trades: {} | Wins: {} | Drawdown: {:.2}% | Halted: {} | Minimum skips: {}",
        report.trades.len(), report.wins, report.max_drawdown * 100.0, report.halted, report.skipped_minimum);
    if let Some(path) = report_path {
        let mut f = fs::File::create(path).map_err(|e| e.to_string())?;
        writeln!(f, "open_time,confidence,stake,net_return,pnl,equity").map_err(|e| e.to_string())?;
        for t in &report.trades {
            writeln!(f, "{},{:.8},{:.8},{:.8},{:.8},{:.8}",
                t.time, t.confidence, t.stake, t.net_return, t.pnl, t.equity)
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}
