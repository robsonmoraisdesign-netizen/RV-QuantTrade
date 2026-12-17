"""Verified multiyear Spot comparison. Never access user accounts."""
from concurrent.futures import ThreadPoolExecutor
import json
import subprocess
import time
from pathlib import Path
from download_archive import download

out=Path("reports")
out.mkdir(exist_ok=True)

def compare(symbol,interval,label,path):
    old=None
    for tag,binary in [("v04","old/target/release/rv-quanttrade"),("v05","target/release/rv-quanttrade")]:
        dest=out/f"{symbol}-{interval}-{label}-{tag}.json"
        subprocess.run([binary,"dynamic",str(path),"--report",str(dest)],check=True,stdout=subprocess.DEVNULL)
        report=json.loads(dest.read_text())
        if tag=="v04":
            old=report["results"][0]
            continue
        assert report["flow"] and len(report["results"])==6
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
            print("EVAL",symbol,interval,label,s["name"],s["trades"],s["wins"],round(s["equity"],5),round(s["drawdown"],6),round(sum(t["cost_impact"] for t in ledger),5),flush=True)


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
        for label,period in [("202201-202302",months[:14]),("202304-202512",months[15:])]:
            combined=Path(f"{symbol}-{label}.csv")
            with combined.open("w") as file:
                for path in pool.map(fetch,[(symbol,"15m",month) for month in period]):
                    file.write(path.read_text().strip()+"\n")
            compare(symbol,"15m",label,combined)
        compare(symbol,"15m","2025-01",Path(f"data/{symbol}-15m-2025-01.csv"))
        compare(symbol,"5m","2026-04",fetch((symbol,"5m","2026-04")))
