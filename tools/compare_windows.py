"""Verified multiyear Spot comparison. Never access user accounts."""
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime, timezone
import csv
import json
import subprocess
import time
from pathlib import Path
from download_archive import download

out=Path("reports")
out.mkdir(exist_ok=True)

RESERVE = "202605-202610"
summary = []
stressed = []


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
    for tag,binary in [("v04","old/target/release/rv-quanttrade"),("v06","target/release/rv-quanttrade")]:
        dest=out/f"{symbol}-{interval}-{label}-{tag}.json"
        subprocess.run([binary,"dynamic",str(path),"--report",str(dest)],check=True,stdout=subprocess.DEVNULL)
        report=json.loads(dest.read_text())
        if tag=="v04":
            old=report["results"][0]
            continue
        assert report["flow"] and len(report["results"])==14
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
        for s,ledger in zip(extra["results"],[extra["ledger"],*extra["comparison_ledgers"]],strict=True):
            stressed.append(summarize(symbol,interval,label,extra,s,ledger))
            print("STRESS",symbol,label,s["name"],s["trades"],round(s["equity"],5),round(s["drawdown"],6),flush=True)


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


assert len(summary) == 2 * 7 * 14
save_summary(summary, out / "resumo.csv")

assert len(stressed)==2*4*14
save_summary(stressed,out / "custos_150.csv")
