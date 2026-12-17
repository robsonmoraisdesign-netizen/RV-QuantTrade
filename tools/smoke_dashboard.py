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
    req=urllib.request.Request(url+"api/demo?mode=dynamic",data=b"",method="POST")
    with urllib.request.urlopen(req,timeout=20) as response:
        report=json.load(response)
    assert report["mode"]=="dynamic" and len(report["results"])==14
    assert report["results"][0]["trades"]==len(report["ledger"])
    audit=report["decision_audit"]
    assert sum(d["positive"] for d in audit)==report["positive_4h"]
    assert sum(d["positive"] for d in audit if d["reason"]!="entrada")==len(report["missed"])
    for i,fold in enumerate(report["folds"],1):
        assert sum(d["decisions"] for d in audit if d["fold"]==i)==fold["test"]
    for d in audit:
        assert d["positive"]+d["negative"]+d["flat"]==d["evaluated"]==d["decisions"]-d["incomplete"]
    with urllib.request.urlopen(urllib.request.Request(url+"api/demo?mode=dynamic&days=7",data=b""),timeout=25) as response:
        week=json.load(response)
    assert sum(f["test"] for f in week["folds"])==672
    if "--browser" in sys.argv:
        from playwright.sync_api import sync_playwright
        with sync_playwright() as pw:
            browser=pw.chromium.launch(channel="chrome")
            page=browser.new_page(locale="pt-BR")
            page.goto(url)
            page.click('[data-source="demo"]')
            page.click('#run')
            page.wait_for_selector('#books tr')
            assert page.locator('#books tr').count()==14
            assert page.locator('#decisions tr').count()==len(audit)
            with page.expect_download() as download:
                page.click('#auditCsv')
            assert download.value.suggested_filename=='rv-auditoria.csv'
            page.select_option('#variant','2')
            page.wait_for_selector('#trace')
            page.select_option('#filter','loss')
            page.select_option('#mode','fixed')
            page.click('#run')
            page.wait_for_selector('#models tr.selected')
            page.route("**/api/binance?*",lambda route: route.fulfill(json=week))
            page.select_option("#autoDays","7")
            page.click("#both")
            page.wait_for_selector("#pairs tr")
            assert page.locator("#pairs tr").count()==14
            page.select_option("#pair","1")
            assert "ETHUSDT" in page.inner_text("#dataset")
            assert "7,00 dias" in page.inner_text("#period")
            with page.expect_download() as saved:
                page.click("#export")
            assert saved.value.suggested_filename.startswith("RV-0.7.0-BTC-ETH-")
            paired=json.loads(saved.value.path().read_text())["reports"]
            assert len(paired)==2 and all(len(r["results"])==14 for r in paired)
            assert paired[0]["results"][2]["excess_pp"]==0
            browser.close()
    print("Dashboard localhost HTTP and walk-forward JSON smoke test passed")
finally:
    proc.terminate()
    proc.wait(timeout=10)
