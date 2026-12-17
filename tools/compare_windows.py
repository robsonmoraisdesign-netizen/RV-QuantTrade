"""Verified multiyear Spot comparison. Never access user accounts."""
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
        control=report["results"][5]
        for field in ["equity","wins","drawdown","trades"]:
            assert abs(old[field]-control[field])<1e-7,field
        for s,ledger in zip(report["results"],[report["ledger"],*report["comparison_ledgers"]],strict=True):
            assert len(ledger)==s["trades"]
            assert abs(sum(t["pnl"] for t in ledger)-(s["equity"]-report["initial"]))<1e-6
            assert all(a["exit_time"]<b["open_time"] for a,b in zip(ledger,ledger[1:]))
            assert all(len(t["path"])==t["bars"]+2 and abs(t["gross"]-t["cost_impact"]-t["pnl"])<1e-8 for t in ledger)
            print("EVAL",symbol,interval,label,s["name"],s["trades"],s["wins"],round(s["equity"],5),round(s["drawdown"],6),round(sum(t["cost_impact"] for t in ledger),5),flush=True)

for symbol in ["BTCUSDT","ETHUSDT"]:
    combined=Path(symbol+"-2022-2025.csv")
    with combined.open("w") as file:
        for year in range(2022,2026):
            for m in range(1,13):
                month=f"{year}-{m:02d}"
                path=Path(f"data/{symbol}-15m-{month}.csv")
                for attempt in range(3):
                    try:
                        download(symbol,"15m",month,path,native=True)
                        break
                    except OSError:
                        if attempt==2:raise
                        time.sleep(2**attempt)
                file.write(path.read_text().strip()+"\n")
    compare(symbol,"15m","2022-2025",combined)
    path=Path(f"data/{symbol}-5m-2026-04.csv")
    download(symbol,"5m","2026-04",path,native=True)
    compare(symbol,"5m","2026-04",path)
