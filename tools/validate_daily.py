"""Audit 60 daily returns per independent pair and scenario using verified Spot candles."""
from concurrent.futures import ThreadPoolExecutor
import csv
from datetime import datetime, timezone
import json
import math
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
import time

from download_archive import download

PAIRS = ("BTCUSDT", "ETHUSDT", "SOLUSDT", "BNBUSDT", "XRPUSDT", "DOGEUSDT")
MONTHS = ("2026-01", "2026-02", "2026-03", "2026-04")
SCENARIOS = ((1, []), (1.5, ["--fee", "0.0015", "--slippage", "0.00075"]))
DAY = 86_400_000
DAYS = 60
START = int(datetime(2026, 1, 1, tzinfo=timezone.utc).timestamp()) * 1000
OUT = Path("reports")


def fetch(root, symbol, month):
    dest = root / f"{symbol}-15m-{month}.csv"
    for attempt in range(4):
        try:
            download(symbol, "15m", month, dest, native=True)
            return dest
        except OSError:
            if attempt == 3:
                raise
            time.sleep(2**attempt)


def write_table(path, rows):
    with path.open("w", encoding="utf-8-sig", newline="") as f:
        writer = csv.DictWriter(f, delimiter=";", fieldnames=list(rows[0]))
        writer.writeheader()
        for row in rows:
            writer.writerow({k: f"{v:.10f}".replace(".", ",") if isinstance(v, float) else v
                             for k, v in row.items()})


def date(ms):
    return datetime.fromtimestamp(ms / 1000, timezone.utc).strftime("%d/%m/%Y")


def close(a, b):
    assert math.isclose(a, b, rel_tol=1e-9, abs_tol=1e-8), (a, b)


def audit(symbol, factor, report):
    days = report["days"]
    assert len(days) == DAYS and "predictions" in report and "models" in report
    initial = report["initial"]
    assert math.isfinite(initial) and initial > 0
    balance = peak = initial
    closing_dd = 0.0
    rows = []
    common = {"Par": symbol, "Custos (x)": factor}
    for i, d in enumerate(days):
        assert d["date_ms"] == START + (DAYS + i) * DAY, (symbol, i, d["date_ms"])
        assert all(math.isfinite(d[k]) for k in ("start", "end", "ret", "hold_ret", "costs"))
        assert d["costs"] >= 0 and d["start"] > 0 and d["end"] >= 0
        assert type(d["trades"]) is int and type(d["wins"]) is int
        assert 0 <= d["wins"] <= d["trades"]
        assert d["hit"] is (d["ret"] >= 0.1)
        segment=report["predictions"][i*24:(i+1)*24]
        assert len(segment)==24
        close(math.prod(1+0.1*max(0,x["actual"]) for x in segment)-1, d["oracle_ret"])
        assert d["ret"] <= d["oracle_ret"]+1e-9
        close(sum(x["pnl"] for x in segment),d["end"]-d["start"])
        close(d["start"], balance)
        close(d["end"] / d["start"] - 1, d["ret"])
        balance = d["end"]
        peak = max(peak, balance)
        closing_dd = max(closing_dd, 1 - balance / peak)
        rows.append({
            **common, "Data UTC": date(d["date_ms"]),
            "Início (USDT)": d["start"], "Fim (USDT)": balance,
            "Resultado líquido (USDT)": balance - d["start"],
            "Teto horário teórico (%)":100*d["oracle_ret"], "Retorno (%)": 100 * d["ret"], "Retorno de referência (%)": 100 * d["hold_ret"],
            "Excesso (p.p.)": 100 * (d["ret"] - d["hold_ret"]),
            "Operações": d["trades"], "Vitórias": d["wins"], "Custos (USDT)": d["costs"],
            "Retorno de pelo menos 10%": "Sim" if d["hit"] else "Não",
        })
    close(balance, report["equity"])
    close(balance / initial, math.prod(1 + d["ret"] for d in days))
    assert closing_dd - 1e-8 <= report["drawdown"] <= 1
    trades = sum(d["trades"] for d in days)
    wins = sum(d["wins"] for d in days)
    costs = sum(d["costs"] for d in days)
    for key, expected in (("trades", trades), ("wins", wins), ("costs", costs)):
        if key in report:
            close(report[key], expected)
    pos = sum(d["ret"] > 0 for d in days)
    neg = sum(d["ret"] < 0 for d in days)
    flat = sum(d["ret"] == 0 for d in days)
    hits = sum(d["hit"] for d in days)
    assert pos + neg + flat == DAYS and hits <= pos
    best = max(days, key=lambda day: day["ret"])
    worst = min(days, key=lambda day: day["ret"])
    upper=max(d["oracle_ret"] for d in days)
    summary = {
        "Teto horário máximo (%)":100*upper,
        "Passiva contínua (USDT)":report["hold_equity"],
        **common, "Início UTC": rows[0]["Data UTC"], "Fim UTC inclusive": rows[-1]["Data UTC"],
        "Dias de treino inicial": DAYS, "Dias de teste": len(days),
        "Inicial (USDT)": initial, "Final (USDT)": balance,
        "Resultado líquido (USDT)": balance - initial,
        "Retorno acumulado (%)": 100 * (balance / initial - 1),
        "Queda máxima (%)": 100 * report["drawdown"],
        "Queda máxima em fechamentos diários (%)": 100 * closing_dd,
        "Operações": trades, "Vitórias": wins, "Custos (USDT)": costs,
        "Dias positivos": pos, "Dias negativos": neg, "Dias zerados": flat,
        "Dias sem operações": sum(d["trades"] == 0 for d in days),
        "Dias com pelo menos 10%": hits,
        "Melhor dia UTC": date(best["date_ms"]), "Melhor retorno (%)": 100 * best["ret"],
        "Pior dia UTC": date(worst["date_ms"]), "Pior retorno (%)": 100 * worst["ret"],
    }
    # FAST and EVAL likewise use fractional returns and drawdowns in stdout.
    print("DAILY", symbol, factor, "best", date(best["date_ms"]), round(best["ret"], 8),
          "worst", date(worst["date_ms"]), round(worst["ret"], 8),
          "positive", pos, "negative", neg, "flat", flat, "hit10", hits,
          "pnl", round(balance - initial, 8), "drawdown", round(report["drawdown"], 8),
          "trades", trades, "wins", wins, "costs", round(costs, 8),
          "upper",round(upper,8),"hold",round(report["hold_equity"],5),"mae",report["mae_model"],"zero",report["mae_zero"],flush=True)
    return rows, summary


def main():
    OUT.mkdir(exist_ok=True)
    details, summaries = [], []
    with TemporaryDirectory(prefix="rv_daily_") as temp, ThreadPoolExecutor(max_workers=4) as pool:
        root = Path(temp)
        for symbol in PAIRS:
            paths = [pool.submit(fetch, root, symbol, m) for m in MONTHS]
            merged = root / f"{symbol}-15m.csv"
            with merged.open("w", encoding="utf-8") as f:
                for job in paths:
                    f.write(job.result().read_text(encoding="utf-8").strip() + "\n")
            assert len(merged.read_text().splitlines()) == 2 * DAYS * 96
            for factor, args in SCENARIOS:
                dest = OUT / f"{symbol}-daily-{int(factor * 100)}.json"
                subprocess.run(["target/release/rv-quanttrade", "daily", str(merged),
                                "--days", str(DAYS), "--report", str(dest), *args],
                               check=True, stdout=subprocess.DEVNULL)
                days, summary = audit(symbol, factor, json.loads(dest.read_text(encoding="utf-8")))
                details.extend(days)
                summaries.append(summary)
    assert len(summaries) == len(PAIRS) * len(SCENARIOS) == 12
    assert len(details) == len(summaries) * DAYS
    write_table(OUT / "diario.csv", details)
    write_table(OUT / "resumo_diario.csv", summaries)


if __name__ == "__main__":
    main()
