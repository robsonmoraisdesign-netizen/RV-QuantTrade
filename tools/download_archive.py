#!/usr/bin/env python3
"""Download and verify one official Binance monthly Spot archive, then normalize to CSV."""
import argparse
import calendar
import csv
import datetime as dt
import hashlib
import io
from pathlib import Path
import re
import urllib.request
import zipfile

from fetch_binance import HEADER, INTERVALS, convert_row, write_csv

BASE = "https://data.binance.vision/data/spot/monthly/klines"


def normalize(content, start, end, step, microseconds):
    rows = []
    for raw in csv.reader(io.StringIO(content)):
        if not raw:
            continue
        if len(raw) != 12:
            raise ValueError("Invalid archive row")
        if microseconds:
            raw[0] = str(int(raw[0]) // 1000)
            raw[6] = str(int(raw[6]) // 1000)
        row = convert_row(raw, end, step)
        if row is None or row[0] != start + len(rows) * step:
            raise ValueError("Archive contains missing or invalid timestamps")
        rows.append(row)
    if len(rows) != (end - start) // step:
        raise ValueError("Incomplete archive month")
    return rows


def get(url):
    with urllib.request.urlopen(url, timeout=45) as response:
        data = response.read(40_000_001)
    if len(data) > 40_000_000:
        raise ValueError("Archive exceeds size limit")
    return data


def download(symbol, interval, month, output, native=False):
    if not re.fullmatch(r"[A-Z0-9]{5,20}", symbol):
        raise ValueError("Invalid symbol")
    y, m = map(int, month.split("-"))
    if f"{y:04d}-{m:02d}" != month:
        raise ValueError("Use YYYY-MM")
    day = dt.datetime(y,m,1,tzinfo=dt.timezone.utc)
    start = int(day.timestamp()*1000)
    end = start + calendar.monthrange(y,m)[1]*86400000
    step = INTERVALS[interval]
    name = f"{symbol}-{interval}-{month}.zip"
    url = f"{BASE}/{symbol}/{interval}/{name}"
    archive = get(url)
    checksum = get(url + ".CHECKSUM").decode("ascii").split()[0].lower()
    if not re.fullmatch(r"[0-9a-f]{64}", checksum) or hashlib.sha256(archive).hexdigest() != checksum:
        raise ValueError("Binance archive SHA-256 mismatch")
    with zipfile.ZipFile(io.BytesIO(archive)) as z:
        members = [i for i in z.infolist() if i.filename == name[:-4]+".csv"]
        if len(members) != 1 or members[0].file_size > 80_000_000:
            raise ValueError("Unexpected archive contents")
        content = z.read(members[0]).decode("utf-8")
    rows = normalize(content,start,end,step,y>=2025)
    if Path(output).exists():
        raise FileExistsError(output)
    if native:
        Path(output).parent.mkdir(parents=True,exist_ok=True)
        Path(output).write_text(content,encoding="utf-8")
    else:
        write_csv(output,rows)
    print(f"Verified SHA-256 {checksum}; {len(rows)} candles saved: {symbol} {month} {interval}",flush=True)


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--symbol",required=True)
    parser.add_argument("--interval",choices=["5m","15m","30m","1h","4h","1d"],default="15m")
    parser.add_argument("--month",required=True)
    parser.add_argument("--output",required=True)
    a=parser.parse_args()
    download(a.symbol,a.interval,a.month,a.output)


if __name__=="__main__":
    main()
