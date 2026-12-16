"""Compare frozen 0.2 and current policies on the same verified Spot archives."""
import json, subprocess, pathlib, collections
from download_archive import download
out=pathlib.Path("reports")
out.mkdir(exist_ok=True)
for symbol in ["BTCUSDT","ETHUSDT"]:
    for month in ["2025-01","2025-06","2025-10","2026-03"]:
        path=pathlib.Path(f"data/{symbol}-{month}.csv")
        download(symbol,"15m",month,path)
        for tag,binary,options in [("v02","old/target/release/rv-quanttrade",[]),("v03","target/release/rv-quanttrade",[]),("v03-hour","target/release/rv-quanttrade",["--group","4"])]:
            dest=out/f"{symbol}-{month}-{tag}.json"
            subprocess.run([binary,"research",str(path),"--report",str(dest),*options],check=True,stdout=subprocess.DEVNULL)
            report=json.loads(dest.read_text())
            sel=report["results"][5]
            reasons=collections.Counter(a["reason"] for f in report["folds"] for a in f.get("audit",[]))
            if tag!="v02":
                assert len(report["ledger"])==sel["trades"]
                assert abs(sum(t["pnl"] for t in report["ledger"])-(sel["equity"]-report["initial"]))<1e-6
                assert sum(reasons.values())==136
            print("COMPARE",symbol,month,tag,sel["trades"],sel["wins"],sel["equity"],sel["drawdown"],reasons.most_common(2),flush=True)
