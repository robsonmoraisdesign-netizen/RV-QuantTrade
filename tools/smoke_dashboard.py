"""Integration test for the compiled local dashboard."""
import json
import os
import tempfile
import queue
import subprocess
import sys
import threading
import urllib.request

tmp=tempfile.TemporaryDirectory()
proc = subprocess.Popen([sys.argv[1], "dashboard", "--no-open"], stdout=subprocess.PIPE,env=dict(os.environ,RV_QUANT_HOME=tmp.name),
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
    assert report["mode"]=="dynamic" and len(report["results"])==18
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
    assert sum(x["decisions"] for x in report["selector_audit"])==750
    candles="open_time,open,high,low,close,volume\n"+"".join(f"{i*60000},100,100.1,99.9,100,10\n" for i in range(2880))
    with urllib.request.urlopen(urllib.request.Request(url+"api/csv?mode=dynamic&days=1",data=candles.encode()),timeout=30) as res:
        minute=json.load(res)
    assert minute["step_ms"]==60000 and sum(x["decisions"] for x in minute["selector_audit"])==1440
    assert all(s["trades"]==0 for s in minute["results"][14:])
    key="?symbol=BTCUSDT&interval=1m"
    with urllib.request.urlopen(urllib.request.Request(url+"api/daily-csv"+key+"&days=1",data=candles.encode())) as response:
        saved_daily=json.load(response)
    with urllib.request.urlopen(urllib.request.Request(url+"api/last"+key,data=b"")) as response:
        assert saved_daily==json.load(response)
    daily=saved_daily["report"]
    assert len(daily["predictions"])==24 and len(daily["days"])==1 and daily["equity"]==100
    assert daily["days"][0]["oracle_ret"]==0
    assert len(daily["swing"]["days"])==1 and daily["swing"]["equity"]==100
    if "--browser" in sys.argv:
        from playwright.sync_api import sync_playwright
        with sync_playwright() as pw:
            browser=pw.chromium.launch(channel="chrome")
            page=browser.new_page(locale="pt-BR")
            page.goto(url)
            page.select_option("#di","1m")
            page.click("#dLast")
            page.wait_for_selector("#dBody tr")
            assert page.locator("#dailyCyclesWindows tr").count()==12
            assert page.locator("#dailySeasonMap button").count()==168
            assert page.locator("#pBody tr").count()==24
            assert page.locator("#opBody tr").count()==2 and page.locator("#opDetail tr").count()==24
            assert page.inner_text("#dHits")=="0 / 1"
            assert "Conta independente" in page.inner_text("#swingSummary")
            page.select_option("#ds","csv")
            page.fill("#dn","1")
            page.set_input_files("#dfiles",{"name":"BTCUSDT-1m-2026-01.csv","mimeType":"text/csv","buffer":candles.encode()})
            page.click("#dRun")
            page.wait_for_function("document.getElementById('dStatus').textContent.includes('Relatório salvo')")
            with page.expect_download() as file:
                page.click("#dJson")
            assert len(json.loads(file.value.path().read_text())["report"]["models"])==1
            page.click("#tabLegacy")
            page.click('[data-source="demo"]')
            page.click('#run')
            page.wait_for_selector('#books tr')
            assert page.locator('#books tr').count()==18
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
            page.route("**/api/binance?*",lambda route: route.fulfill(json=minute if "interval=1m" in route.request.url else week))
            page.select_option("#autoDays","7")
            page.click("#both")
            page.wait_for_selector("#pairs tr")
            assert page.locator("#pairs tr").count()==18
            page.select_option("#pair","1")
            assert "ETHUSDT" in page.inner_text("#dataset")
            assert "7,00 dias" in page.inner_text("#period")
            with page.expect_download() as saved:
                page.click("#export")
            assert saved.value.suggested_filename.startswith("RV-0.9.4-BTC-ETH-")
            paired=json.loads(saved.value.path().read_text())["reports"]
            assert len(paired)==2 and all(len(r["results"])==18 for r in paired)
            assert paired[0]["results"][2]["excess_pp"]==0
            page.click("#six")
            page.wait_for_selector("#pairs tr:nth-child(6):last-child")
            assert page.locator("#dynamicCyclesAccounts tr").count()==6
            assert page.locator("#dynamicSeasonMap button").count()==168
            page.select_option("#dynamicSeasonMetric","volume")
            assert page.is_visible("#portfolioStats")
            with page.expect_download() as saved:
                page.click("#export")
            bundle=json.loads(saved.value.path().read_text())
            assert len(bundle["reports"])==6 and bundle["portfolio"]["equity"]>0
            page.select_option("#fastDays","1")
            page.click("#quick")
            page.wait_for_selector("#pairs tr:nth-child(6):last-child")
            page.wait_for_function("document.getElementById('variant').value==='17'")
            assert page.locator("#quickRows tr").count()==4
            assert page.input_value("#variant")=="17"
            page.select_option("#pair","5")
            assert "DOGEUSDT" in page.inner_text("#dataset")
            with page.expect_download() as saved:
                page.click("#export")
            assert len(json.loads(saved.value.path().read_text())["reports"])==6
            browser.close()
    print("Dashboard localhost HTTP and walk-forward JSON smoke test passed")
finally:
    proc.terminate()
    proc.wait(timeout=10)
    tmp.cleanup()
