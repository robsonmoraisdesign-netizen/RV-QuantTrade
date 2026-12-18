use rv_quanttrade::{backtest::{run, Config}, data::{read_csv, synthetic}, dashboard, market, research};
use std::{env, fs, io::Write, process::ExitCode};

fn main() -> ExitCode {
    match execute() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => { eprintln!("Error: {e}"); ExitCode::FAILURE }
    }
}

fn execute() -> Result<(), String> {
    let mut args = env::args().skip(1);
    let command = args.next().unwrap_or_else(|| "dashboard".into());
    if command == "dashboard" {
        let open = match args.next().as_deref(){None=>true,Some("--no-open")=>false,_=>return Err("Unknown dashboard option".into())};
        return dashboard::serve(open);
    }
    if command == "fetch" {
        let symbol=args.next().ok_or("Provide symbol")?;
        let interval=args.next().ok_or("Provide interval")?;
        let start=args.next().ok_or("Provide start UTC milliseconds")?.parse().map_err(|_|"Invalid start")?;
        let end=args.next().ok_or("Provide end UTC milliseconds")?.parse().map_err(|_|"Invalid end")?;
        let path=args.next().ok_or("Provide CSV output path")?;
        let rows=market::download(&symbol,&interval,start,end)?;
        let mut file=fs::OpenOptions::new().write(true).create_new(true).open(path).map_err(|e|e.to_string())?;
        file.write_all(market::csv(&rows).as_bytes()).map_err(|e|e.to_string())?;
        println!("Downloaded {} closed candles",rows.len());return Ok(());
    }
    let is_research=command=="dynamic"||command=="research"||command=="research-demo";
    let rows = match command.as_str() {
        "demo" | "research-demo" => {
            println!("DEMO: fictional market data. Not evidence of profitability.");
            synthetic(1500)
        },
        "daily" | "dynamic" | "backtest" | "research" => read_csv(args.next().ok_or("Provide the input CSV path")?)?,
        "help" | "--help" | "-h" => {
            println!("RV-QuantTrade 0.9.2 | Research only\n\nCommands:\n  daily <file.csv> --days 30 --report daily.json\n  dynamic <file.csv> --report result.json\n  dashboard [--no-open]\n  demo\n  backtest <file.csv>\n  research-demo\n  research <file.csv>\n  fetch <symbol> <interval> <start_ms> <end_ms> <output.csv>\n\nResearch: --group 1|4|16\nOptions: --capital 100 --fraction 0.10 --fee 0.001 --slippage 0.0005\n         --min-order 5 --confidence 0.65 --max-drawdown 0.10 --report trades.csv");
            return Ok(());
        },
        _ => return Err(format!("Unknown command: {command}")),
    };
    let mut days=30usize;
    let mut group=1usize;
    let mut cfg = Config::default();
    let mut report_path = None;
    while let Some(key) = args.next() {
        let value = args.next().ok_or_else(|| format!("Missing value for {key}"))?;
        if key == "--report" { report_path = Some(value); continue; }
        if key=="--days" && command=="daily"{days=value.parse().map_err(|_|"Invalid test days")?;continue;}
        if key=="--group" && is_research {group=value.parse().map_err(|_|"Invalid group")?;continue;}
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
    if matches!(command.as_str(),"dynamic"|"daily"){
        let json=if command=="daily" {rv_quanttrade::daily::run(&rows,cfg,days)?} else {rv_quanttrade::dynamic::run(&rows,cfg)?};
        if let Some(path)=report_path {fs::write(path,json).map_err(|e|e.to_string())?;}else{println!("{json}");}
        return Ok(());
    }
    if is_research {
        let report=research::grouped(&rows,cfg,group)?;
        println!("WALK-FORWARD RESEARCH | {} candles | quote currency units",report.candles);
        for (i,f) in report.folds.iter().enumerate(){println!("Fold {}: train={} validation={} test={} selected={}",i+1,f.train,f.validation,f.test,f.selected);}
        for s in &report.results{println!("{:<25} equity={:>10.4} return={:+.4}% trades={} wins={} drawdown={:.4}% precision={:?} recall={:?} brier={:?}",s.name,s.equity,(s.equity/report.initial-1.0)*100.0,s.trades,s.wins,s.drawdown*100.0,s.precision(),s.recall(),s.brier());}
        if let Some(path)=report_path{fs::write(path,report.json()).map_err(|e|e.to_string())?;}
        return Ok(());
    }
    let report = run(&rows, cfg)?;
    println!("PAPER BACKTEST | quote currency units");
    println!("Training: {} | holdout: {}", report.train_samples, report.test_samples);
    println!("Accuracy: {:.2}% | Brier score: {:.4}", report.accuracy * 100.0, report.brier_score);
    println!("Initial: {:.4} | Final: {:.4} | Net: {:+.4}%",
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
