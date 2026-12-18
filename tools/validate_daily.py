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
WINDOWS = {"202601-202604": (1, 60), "202605-202608": (5, 63)}
SCENARIOS = ((1, []), (1.5, ["--fee", "0.0015", "--slippage", "0.00075"]))
DAY = 86_400_000
DAYS = 60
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


def audit(symbol, factor, report, period, method):
    first_month, train = WINDOWS[period]
    start_ms = int(datetime(2026, first_month, 1, tzinfo=timezone.utc).timestamp()) * 1000
    swing = method == "SWING"
    account = report["swing"] if swing else report
    days = account["days"]
    assert len(days) == DAYS and "predictions" in report and "models" in report
    initial = report["initial"]
    assert math.isfinite(initial) and initial > 0
    balance = peak = initial
    closing_dd = 0.0
    rows = []
    common = {"Par": symbol, "Custos (x)": factor, "Janela": period, "Método": method}
    assert len(report["predictions"]) == 24 * DAYS
    for i, d in enumerate(days):
        assert d["date_ms"] == start_ms + (train + i) * DAY, (symbol, i, d["date_ms"])
        reference = report["days"][i]
        assert d["date_ms"] == reference["date_ms"]
        hold_ret = reference["hold_ret"]
        assert math.isfinite(hold_ret)
        assert all(math.isfinite(d[k]) for k in ("start", "end", "ret", "oracle_ret", "costs"))
        assert d["costs"] >= 0 and d["start"] > 0 and d["end"] >= 0
        assert type(d["trades"]) is int and type(d["wins"]) is int
        assert 0 <= d["wins"] <= d["trades"]
        assert d["hit"] is (d["ret"] >= 0.1)
        assert d["ret"] <= d["oracle_ret"] + 1e-9
        if swing:
            assert d["trades"] <= 1
            close(hold_ret, 0.1 * d["actual"])
            assert d["trades"] == int(d["action"] == "entrada")
            close(d["oracle_ret"], 0.1 * max(0, d["actual"]))
            close(d["ret"], 0.1 * d["actual"] if d["trades"] else 0)
            assert d["wins"] == int(d["ret"] > 0)
        else:
            segment = report["predictions"][i*24:(i+1)*24]
            close(math.prod(1 + 0.1 * max(0, x["actual"]) for x in segment) - 1, d["oracle_ret"])
            close(sum(x["pnl"] for x in segment), d["end"] - d["start"])
        close(d["start"], balance)
        close(d["end"] / d["start"] - 1, d["ret"])
        balance = d["end"]
        peak = max(peak, balance)
        closing_dd = max(closing_dd, 1 - balance / peak)
        rows.append({
            **common, "Data UTC": date(d["date_ms"]),
            "Início (USDT)": d["start"], "Fim (USDT)": balance,
            "Resultado líquido (USDT)": balance - d["start"],
            "Teto horário teórico (%)": None if swing else 100*d["oracle_ret"],
            "Teto diário teórico (uma decisão, %)": 100*d["oracle_ret"] if swing else None,
            "Ação diária": d.get("action"), "Previsão diária (fração)": d.get("expected"),
            "Realizado diário (fração)": d.get("actual"), "Grupo": d.get("bucket"),
            "Amostras": d.get("n"), "Probabilidade (fração)": d.get("p_win"),
            "Retorno (%)": 100 * d["ret"], "Retorno de referência (%)": 100 * hold_ret,
            "Excesso (p.p.)": 100 * (d["ret"] - hold_ret),
            "Operações": d["trades"], "Vitórias": d["wins"], "Custos (USDT)": d["costs"],
            "Retorno de pelo menos 10%": "Sim" if d["hit"] else "Não",
        })
    close(balance, account["equity"])
    close(balance / initial, math.prod(1 + d["ret"] for d in days))
    assert closing_dd - 1e-8 <= account["drawdown"] <= 1
    trades = sum(d["trades"] for d in days)
    wins = sum(d["wins"] for d in days)
    costs = sum(d["costs"] for d in days)
    for key, expected in (("trades", trades), ("wins", wins), ("costs", costs)):
        if key in account:
            close(account[key], expected)
    pos = sum(d["ret"] > 0 for d in days)
    neg = sum(d["ret"] < 0 for d in days)
    flat = sum(d["ret"] == 0 for d in days)
    hits = sum(d["hit"] for d in days)
    assert pos + neg + flat == DAYS and hits <= pos
    best = max(days, key=lambda day: day["ret"])
    worst = min(days, key=lambda day: day["ret"])
    upper=max(d["oracle_ret"] for d in days)
    summary = {
        "Teto horário máximo (%)": None if swing else 100*upper,
        "Teto diário máximo (uma decisão, %)": 100*upper if swing else None,
        "Suspensão": "Sim" if account["halted"] else "Não",
        "Excesso sobre passiva contínua (USDT)": balance - report["hold_equity"],
        "Passiva contínua (USDT)":report["hold_equity"],
        **common, "Início UTC": rows[0]["Data UTC"], "Fim UTC inclusive": rows[-1]["Data UTC"],
        "Dias de treino inicial": train, "Dias de teste": len(days),
        "Inicial (USDT)": initial, "Final (USDT)": balance,
        "Resultado líquido (USDT)": balance - initial,
        "Retorno acumulado (%)": 100 * (balance / initial - 1),
        "Queda máxima (%)": 100 * account["drawdown"],
        "Queda máxima em fechamentos diários (%)": 100 * closing_dd,
        "Operações": trades, "Vitórias": wins, "Custos (USDT)": costs,
        "Dias positivos": pos, "Dias negativos": neg, "Dias zerados": flat,
        "Dias sem operações": sum(d["trades"] == 0 for d in days),
        "Dias com pelo menos 10%": hits,
        "Melhor dia UTC": date(best["date_ms"]), "Melhor retorno (%)": 100 * best["ret"],
        "Pior dia UTC": date(worst["date_ms"]), "Pior retorno (%)": 100 * worst["ret"],
    }
    # FAST and EVAL likewise use fractional returns and drawdowns in stdout.
    errors = (["mae", report["mae_model"], "zero", report["mae_zero"]] if not swing else [])
    print(method, symbol, factor, "best", date(best["date_ms"]), round(best["ret"], 8),
          "worst", date(worst["date_ms"]), round(worst["ret"], 8),
          "positive", pos, "negative", neg, "flat", flat, "hit10", hits,
          "pnl", round(balance - initial, 8), "drawdown", round(account["drawdown"], 8),
          "trades", trades, "wins", wins, "costs", round(costs, 8),
          "upper", round(upper, 8), *errors,
          "hold", round(report["hold_equity"], 5), "period", period, flush=True)
    return rows, summary


WEEK = ("segunda", "terça", "quarta", "quinta", "sexta", "sábado", "domingo")


def weighted(cells, field):
    count = sum(c["n"] for c in cells)
    return math.fsum(c["n"] * c[field] for c in cells) / count if count else None


def audit_season(symbol, factor, report, period):
    # The Rust profile is already in Fortaleza time. No second UTC conversion.
    season = report["season"]
    result = {"pair": symbol, "period": period, "factor": factor}
    for method in ("base", "calendar", "adaptive"):
        account = season[method]
        assert type(account["trades"]) is int and type(account["wins"]) is int
        assert 0 <= account["wins"] <= account["trades"]
        assert all(math.isfinite(account[k]) for k in ("equity", "costs", "drawdown"))
        assert account["equity"] > 0 and account["costs"] >= 0 and 0 <= account["drawdown"] <= 1
        if not account["trades"]:
            close(account["equity"], report["initial"])
            close(account["costs"], 0)
        result[method] = {key: account[key] for key in ("equity", "trades", "wins", "drawdown", "costs")}

    # A valid run can have no qualifying entry. Inspect only signals actually emitted.
    for event in season.get("signals", []):
        assert all(math.isfinite(event[k]) for k in
                   ("time", "expected", "open", "close", "exit_time", "net", "low"))
        assert event["time"] < event["exit_time"] and event["open"] > 0 and event["close"] > 0

    cells = season["profile"]
    by_hour = {hour: [] for hour in range(24)}
    by_day = {day: [] for day in range(7)}
    seen = set()
    for c in cells:
        day, hour = c["day"], c["hour"]
        assert type(day) is int and day in by_day and type(hour) is int and hour in by_hour
        assert (day, hour) not in seen
        seen.add((day, hour))
        assert type(c["n"]) is int and c["n"] >= 0
        assert all(math.isfinite(c[k]) for k in ("volume", "volatility", "net"))
        assert c["volume"] >= 0 and c["volatility"] >= 0
        by_hour[hour].append(c)
        by_day[day].append(c)
    assert len(seen) == 168
    hours = {h: weighted(group, "volume") for h, group in by_hour.items()}
    days = {d: weighted(group, "volume") for d, group in by_day.items()}
    assert None not in hours.values() and None not in days.values()
    weekend = weighted([c for c in cells if c["day"] >= 5], "volume")
    weekday = weighted([c for c in cells if c["day"] < 5], "volume")
    result.update(weekend_ratio=round(weekend / weekday, 8) if weekday else None,
                  peak=max(hours, key=hours.get), quiet=min(hours, key=hours.get),
                  peakday=max(days, key=days.get), quietday=min(days, key=days.get))
    print("SEASON " + json.dumps(result, separators=(",", ":"), allow_nan=False), flush=True)

    def row(group, day=None, hour=None):
        n = sum(c["n"] for c in group)
        return {
            "Par": symbol, "Janela": period, "Custos (x)": factor,
            "Dia da semana (Fortaleza)": WEEK[day] if day is not None else None,
            "Hora (Fortaleza UTC-3)": hour, "Observações": n,
            "Volume médio (ativo base)": weighted(group, "volume"),
            "Amplitude relativa média (%)": 100 * weighted(group, "volatility") if n else None,
            "Retorno líquido médio em 4 h (%)": 100 * weighted(group, "net") if n else None,
        }

    grid = [row([c], c["day"], c["hour"]) for c in sorted(cells, key=lambda c: (c["day"], c["hour"]))]
    totals = [row(group, day=d) for d, group in by_day.items()]
    totals.extend(row(group, hour=h) for h, group in by_hour.items())
    return grid, totals


def main():
    OUT.mkdir(exist_ok=True)
    details, summaries = [], []
    seasons, seasonal_totals = [], []
    with TemporaryDirectory(prefix="rv_daily_") as temp, ThreadPoolExecutor(max_workers=4) as pool:
        root = Path(temp)
        for period, (first_month, train) in WINDOWS.items():
            months = [f"2026-{m:02d}" for m in range(first_month, first_month + 4)]
            for symbol in PAIRS:
                paths = [pool.submit(fetch, root, symbol, m) for m in months]
                merged = root / f"{symbol}-15m-{period}.csv"
                with merged.open("w", encoding="utf-8") as f:
                    for job in paths:
                        f.write(job.result().read_text(encoding="utf-8").strip() + "\n")
                assert len(merged.read_text().splitlines()) == (train + DAYS) * 96
                for factor, args in SCENARIOS:
                    dest = OUT / f"{symbol}-daily-{period}-{int(factor * 100)}.json"
                    subprocess.run(["target/release/rv-quanttrade", "daily", str(merged),
                                    "--days", str(DAYS), "--report", str(dest), *args],
                                   check=True, stdout=subprocess.DEVNULL)
                    report = json.loads(dest.read_text(encoding="utf-8"))
                    grid, totals = audit_season(symbol, factor, report, period)
                    seasons.extend(grid)
                    seasonal_totals.extend(totals)
                    for method in ("DAILY", "SWING"):
                        days, summary = audit(symbol, factor, report, period, method)
                        details.extend(days)
                        summaries.append(summary)
    assert len(summaries) == len(PAIRS) * len(SCENARIOS) * len(WINDOWS) * 2 == 48
    assert len(details) == len(summaries) * DAYS
    assert len(seasons) == 168 * len(summaries) // 2
    assert len(seasonal_totals) == 31 * len(summaries) // 2
    write_table(OUT / "sazonalidade.csv", seasons)
    write_table(OUT / "sazonalidade_resumo.csv", seasonal_totals)
    write_table(OUT / "diario.csv", details)
    write_table(OUT / "resumo_diario.csv", summaries)


if __name__ == "__main__":
    main()
