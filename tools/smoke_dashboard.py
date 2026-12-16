"""Integration test for the compiled local dashboard."""
import json
import queue
import subprocess
import sys
import threading
import urllib.request

proc = subprocess.Popen([sys.argv[1], "dashboard", "--no-open"], stdout=subprocess.PIPE,
                        stderr=subprocess.STDOUT, text=True, bufsize=1)
lines = queue.Queue()
threading.Thread(target=lambda: [lines.put(line) for line in proc.stdout], daemon=True).start()
try:
    url = None
    for _ in range(8):
        line = lines.get(timeout=20).strip()
        if line.startswith("http://127.0.0.1:"):
            url=line
            break
    assert url, "Dashboard URL not printed"
    with urllib.request.urlopen(url, timeout=10) as r:
        assert b"RV QuantTrade" in r.read()
    req=urllib.request.Request(url+"api/demo",data=b"",method="POST")
    with urllib.request.urlopen(req,timeout=90) as r:
        report=json.load(r)
    assert report["candles"]==1500 and len(report["folds"])==4 and len(report["results"])==8
    assert report["results"][-1]["equity"]==100.0
    print("Dashboard localhost HTTP and walk-forward JSON smoke test passed")
finally:
    proc.terminate()
    proc.wait(timeout=10)
