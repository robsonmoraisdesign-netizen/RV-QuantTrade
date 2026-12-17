"""Verified multiyear Spot comparison. Never access user accounts."""
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime, timezone
import csv
import json
import subprocess
import time
from pathlib import Path
from download_archive import download
from fetch_binance import INTERVALS

out=Path("reports")
out.mkdir(exist_ok=True)

RESERVE = "202605-202610"
summary = []
stressed = []
ACCOUNTS = 18
FAST_INDICES = (2, 14, 15, 16, 17)
FAST_PAIRS = ("BTCUSDT", "ETHUSDT", "SOLUSDT", "BNBUSDT", "XRPUSDT", "DOGEUSDT")
FAST_MONTHS = ("2026-06", "2026-11", "2026-09")
FAST_COSTS = ((1, "0.001", "0.0005"), (1.5, "0.0015", "0.00075"))


def utc(ms):
    return datetime.fromtimestamp(ms / 1000, timezone.utc).strftime("%d/%m/%Y %H:%M")


def summarize(symbol, interval, label, report, s, ledger):
    test = sum(f["test"] for f in report["folds"])
    step = report["step_ms"]
    initial = report["initial"]
    n = len(ledger)
    held = sum(t["bars"] for t in ledger)
    assert held == s["bars_held"] and held <= test
    assert sum(t["pnl"] > 0 for t in ledger) == s["wins"]
    assert len(s["points"]) == 1 + len(report["folds"])
    assert abs(s["points"][-1] - s["equity"]) < 1e-6
    return {
        "Par": symbol, "Intervalo": interval, "Versão": report["version"],
        "Amostra": "Teste adicional" if label == "202601-202603" else "Exploratória",
        "Período": label.replace("-", " a ") if len(label) == 13 else label[5:] + "/" + label[:4],
        "Início do teste UTC": utc(report["first_test"]),
        "Fim exclusivo UTC": utc(report["last_test"] + step),
        "Velas de treino inicial": report["candles"] - test, "Velas de teste": test,
        "Estratégia": s["name"], "Inicial (USDT)": initial, "Final (USDT)": s["equity"],
        "Bruto (USDT)": sum(t["gross"] for t in ledger),
        "Custos (USDT)": sum(t["cost_impact"] for t in ledger),
        "Líquido (USDT)": s["equity"] - initial,
        "Retorno líquido (%)": 100 * (s["equity"] / initial - 1),
        "Queda máxima (%)": 100 * s["drawdown"],
        "Excesso sobre manter (p.p.)": 100*(s["equity"]-report["results"][2]["equity"])/initial,
        "Líquido menos maior ganho sem redimensionar": s["equity"]-initial-max([0]+[t["pnl"] for t in ledger]),
        "Operações": n, "Vitórias": s["wins"],
        "Perdas": sum(t["pnl"] < 0 for t in ledger),
        "Acerto (%)": 100 * s["wins"] / n if n else None,
        "Média líquida por operação (USDT)": (s["equity"] - initial) / n if n else None,
        "Duração média (min)": held * step / 60000 / n if n else None,
        "Tempo em posição (%)": 100 * held / test,
        "Blocos positivos": sum(b > a for a, b in zip(s["points"], s["points"][1:])),
        "Suspensão": "Sim" if s["halted"] else "Não",
    }


def save_summary(rows, path):
    # BOM and locale-specific separators for Brazilian Excel. Undefined rates stay empty.
    with path.open("w", newline="", encoding="utf-8-sig") as stream:
        writer = csv.DictWriter(stream, fieldnames=list(rows[0]), delimiter=";")
        writer.writeheader()
        for row in rows:
            writer.writerow({k: f"{v:.8f}".replace(".", ",") if isinstance(v, float) else v
                             for k, v in row.items()})


def compare(symbol,interval,label,path):
    old=None
    for tag,binary in [("v04","old/target/release/rv-quanttrade"),("current","target/release/rv-quanttrade")]:
        dest=out/f"{symbol}-{interval}-{label}-{tag}.json"
        subprocess.run([binary,"dynamic",str(path),"--report",str(dest)],check=True,stdout=subprocess.DEVNULL)
        report=json.loads(dest.read_text())
        if tag=="v04":
            old=report["results"][0]
            continue
        dest.rename(out / f"{symbol}-{interval}-{label}-v{report['version']}.json")
        assert report["flow"] and len(report["results"]) == ACCOUNTS
        audit=report["decision_audit"]
        assert sum(d["positive"] for d in audit)==report["positive_4h"]
        assert sum(d["decisions"] for d in audit)==sum(f["test"] for f in report["folds"])
        if label=="2025-01":
            for row in audit:
                print("CHECKJAN",symbol,json.dumps(row,ensure_ascii=False),flush=True)
        control=report["results"][5]
        for field in ["equity","wins","drawdown","trades"]:
            assert abs(old[field]-control[field])<1e-7,field
        for s,ledger in zip(report["results"],[report["ledger"],*report["comparison_ledgers"]],strict=True):
            assert len(ledger)==s["trades"]
            assert abs(sum(t["pnl"] for t in ledger)-(s["equity"]-report["initial"]))<1e-6
            assert all(a["exit_time"]<b["open_time"] for a,b in zip(ledger,ledger[1:]))
            assert all(len(t["path"])==t["bars"]+2 and abs(t["gross"]-t["cost_impact"]-t["pnl"])<1e-8 for t in ledger)
            summary.append(summarize(symbol, interval, label, report, s, ledger))
            print("EVAL",symbol,interval,label,s["name"],s["trades"],s["wins"],round(s["equity"],5),round(s["drawdown"],6),round(sum(t["cost_impact"] for t in ledger),5),flush=True)


    if label in (RESERVE,"2026-11","202601-202603","2025-01"):
        stress=out/f"{symbol}-{interval}-{label}-stress.json"
        subprocess.run(["target/release/rv-quanttrade","dynamic",str(path),"--fee","0.0015","--slippage","0.00075","--report",str(stress)],check=True)
        extra=json.loads(stress.read_text())
        assert len(extra["results"]) == ACCOUNTS
        for s,ledger in zip(extra["results"],[extra["ledger"],*extra["comparison_ledgers"]],strict=True):
            stressed.append(summarize(symbol,interval,label,extra,s,ledger))
            print("STRESS",symbol,label,s["name"],s["trades"],round(s["equity"],5),round(s["drawdown"],6),flush=True)


def quick_month(symbol, month, path):
    # The previous engine does not accept minute bars. Each invocation starts fresh.
    rows = []
    for multiplier, fee, slip in FAST_COSTS:
        # Parse stdout directly, avoiding 24 additional full JSON artifacts.
        report = json.loads(subprocess.check_output([
            "target/release/rv-quanttrade", "dynamic", str(path),
            "--fee", fee, "--slippage", slip,
        ]))
        assert report["flow"] and len(report["results"]) == ACCOUNTS
        assert report["step_ms"] == INTERVALS["1m"] == 60000
        assert report["settings"]["fee"] == float(fee)
        assert report["settings"]["slippage"] == float(slip)
        assert report["candles"] == 30 * 1440  # June and November
        assert sum(f["test"] for f in report["folds"]) == report["candles"] // 2
        ledgers = [report["ledger"], *report["comparison_ledgers"]]
        hold = report["results"][2]
        for idx, (s, ledger) in enumerate(zip(report["results"], ledgers, strict=True)):
            assert len(ledger) == s["trades"]
            assert abs(sum(t["pnl"] for t in ledger) - (s["equity"] - report["initial"])) < 1e-6
            assert all(a["exit_time"] < b["open_time"] for a, b in zip(ledger, ledger[1:]))
            assert all(len(t["path"]) == t["bars"] + 2 and
                       abs(t["gross"] - t["cost_impact"] - t["pnl"]) < 1e-8 for t in ledger)
            row = summarize(symbol, "1m", month, report, s, ledger)
            if idx not in FAST_INDICES:
                continue
            wins = [t["pnl"] for t in ledger if t["pnl"] > 0]
            losses = [t["pnl"] for t in ledger if t["pnl"] < 0]
            row.update({
                "Índice": idx, "Multiplicador dos custos": multiplier,
                "Taxa por lado (%)": 100 * float(fee),
                "Deslizamento por lado (%)": 100 * float(slip),
                "Ganho médio líquido (USDT)": sum(wins) / len(wins) if wins else None,
                "Perda média líquida (USDT)": sum(losses) / len(losses) if losses else None,
                "Saldo de comprar e manter (USDT)": hold["equity"],
                "Retorno de comprar e manter (%)": 100 * (hold["equity"] / report["initial"] - 1),
                "Queda de comprar e manter (%)": 100 * hold["drawdown"],
            })
            rows.append(row)
            duration = row["Duração média (min)"]
            print("FAST", symbol, month, multiplier, idx, s["trades"], s["wins"],
                  round(s["equity"], 6), round(s["drawdown"], 7),
                  round(row["Custos (USDT)"], 6),
                  round(duration, 3) if duration is not None else "NA", flush=True)
    return rows


def fetch(item):
    symbol,interval,month=item
    path=Path(f"data/{symbol}-{interval}-{month}.csv")
    for attempt in range(4):
        try:
            download(symbol,interval,month,path,native=True)
            return path
        except OSError:
            if attempt==3:raise
            time.sleep(2**attempt)

# March 2023 failed the BTC interval check. Keep both markets aligned.
months=[f"{year}-{m:02d}" for year in range(2022,2026) for m in range(1,13)]
with ThreadPoolExecutor(max_workers=4) as pool:
    for symbol in ["BTCUSDT","ETHUSDT"]:
        for label,period in [("202201-202302",months[:14]),("202304-202512",months[15:]),
                             ("202601-202603", [f"2026-{m:02d}" for m in range(1,4)]),
                             (RESERVE, [f"2026-{m:02d}" for m in range(5, 11)])]:
            combined=Path(f"{symbol}-{label}.csv")
            with combined.open("w") as file:
                for path in pool.map(fetch,[(symbol,"15m",month) for month in period]):
                    file.write(path.read_text().strip()+"\n")
            compare(symbol,"15m",label,combined)
        compare(symbol,"15m","2025-01",Path(f"data/{symbol}-15m-2025-01.csv"))
        compare(symbol,"15m","2026-11",fetch((symbol,"15m","2026-11")))
        compare(symbol,"5m","2026-04",fetch((symbol,"5m","2026-04")))


assert len(summary) == 2 * 7 * ACCOUNTS
save_summary(summary, out / "resumo.csv")

assert len(stressed)==2*4*ACCOUNTS
save_summary(stressed,out / "custos_150.csv")

# Parallelize archive I/O only. Limit peak memory to one running simulator.
quick = []
inputs = [(pair, "1m", month) for month in FAST_MONTHS for pair in FAST_PAIRS]
with ThreadPoolExecutor(max_workers=4) as pool:
    for (pair, _, month), path in zip(inputs, pool.map(fetch, inputs), strict=True):
        quick.extend(quick_month(pair, month, path))
assert len(quick) == len(inputs) * len(FAST_COSTS) * len(FAST_INDICES)
save_summary(quick, out / "rapidas.csv")
