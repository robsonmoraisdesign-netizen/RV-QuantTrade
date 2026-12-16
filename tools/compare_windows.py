"""Reproducible independent windows and merged series, no private data."""
import json
from pathlib import Path
import subprocess
from download_archive import download

out=Path("reports")
out.mkdir(exist_ok=True)

def compare(symbol,interval,label,path):
    for tag,binary,cmd,index in [("v03","old/target/release/rv-quanttrade","research",5),
                                 ("v04","target/release/rv-quanttrade","dynamic",0)]:
        dest=out/f"{symbol}-{interval}-{label}-{tag}.json"
        subprocess.run([binary,cmd,str(path),"--report",str(dest)],check=True,stdout=subprocess.DEVNULL)
        r=json.loads(dest.read_text())
        s=r["results"][index]
        assert len(r["ledger"])==s["trades"]
        assert abs(sum(t["pnl"] for t in r["ledger"])-(s["equity"]-r["initial"]))<1e-6
        if tag=="v04":
            assert r["flow"]
            assert all(a["exit_time"]<b["open_time"] for a,b in zip(r["ledger"],r["ledger"][1:]))
            assert all(0<t["bars"]*r["step_ms"]<=14400000 for t in r["ledger"])
        print("COMPARE",symbol,interval,label,tag,s["trades"],s["wins"],round(s["equity"],5),
              round(s["drawdown"],6),[round(b["equity"],5) for b in r["results"][1:]] if tag=="v04" else [],flush=True)

for symbol in ["BTCUSDT","ETHUSDT"]:
    chunks=[]
    for month in ["2025-01","2025-02","2025-03"]:
        path=Path(f"data/{symbol}-15m-{month}.csv")
        download(symbol,"15m",month,path,native=True)
        chunks.append(path.read_text().strip())
        compare(symbol,"15m",month,path)
    joined=Path(f"data/{symbol}-quarter.csv")
    joined.write_text("\n".join(chunks)+"\n")
    compare(symbol,"15m","Q1-2025",joined)
    path=Path(f"data/{symbol}-5m-2026-04.csv")
    download(symbol,"5m","2026-04",path,native=True)
    compare(symbol,"5m","2026-04",path)
