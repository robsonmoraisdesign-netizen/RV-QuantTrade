#!/usr/bin/env python3
"""Public Binance Spot OHLCV collector. No account, keys, or order endpoints."""
import argparse
import csv
import datetime as dt
import json
import math
import os
from pathlib import Path
import re
import tempfile
import time
import urllib.parse
import urllib.request

BASE = "https://data-api.binance.vision/api/v3/klines"
INTERVALS = {"1m": 60_000, "3m": 180_000, "5m": 300_000, "15m": 900_000,
             "30m": 1_800_000, "1h": 3_600_000, "2h": 7_200_000, "4h": 14_400_000,
             "1d": 86_400_000}
HEADER = ["open_time", "open", "high", "low", "close", "volume"]


def utc_ms(date):
    return int(dt.datetime.strptime(date, "%Y-%m-%d").replace(
        tzinfo=dt.timezone.utc).timestamp() * 1000)


def complete_before():
    # Safety margin against close-boundary and modest local clock drift.
    return int(time.time() * 1000) - 2000


def request_page(symbol, interval, start, end):
    query = urllib.parse.urlencode(dict(symbol=symbol, interval=interval,
                                       startTime=start, endTime=end - 1, limit=1000))
    req = urllib.request.Request(BASE + "?" + query, headers={"User-Agent": "RV-QuantTrade/0.1"})
    with urllib.request.urlopen(req, timeout=25) as response:
        payload = json.load(response)
    if not isinstance(payload, list):
        raise ValueError("Binance returned an unexpected response")
    return payload


def convert_row(row, end, step):
    if not isinstance(row, list) or len(row) < 7:
        raise ValueError("Malformed candle")
    opening, closing = int(row[0]), int(row[6])
    if closing >= end:
        return None
    if closing != opening + step - 1:
        raise ValueError("Unexpected candle interval")
    o, h, l, c, v = map(float, row[1:6])
    if not all(math.isfinite(x) for x in [o, h, l, c, v]):
        raise ValueError("Non-finite candle")
    if l <= 0 or h < max(o, c) or l > min(o, c) or v < 0:
        raise ValueError("Invalid OHLCV")
    return [opening, *row[1:6]]


def fetch_range(symbol, interval, start, end, fetch=request_page):
    step = INTERVALS[interval]
    cursor, rows = start, []
    while cursor + step <= end:
        payload = fetch(symbol, interval, cursor, end)
        if not payload:
            break
        old_cursor = cursor
        for raw in payload:
            row = convert_row(raw, end, step)
            if row is None:
                break
            if row[0] != cursor:
                raise ValueError(f"Missing or duplicate candle: expected {cursor}, got {row[0]}")
            rows.append(row)
            cursor += step
        if cursor == old_cursor:
            break
        if len(rows) > 250_000:
            raise ValueError("Too many rows. Use a shorter date range.")
        if len(payload) < 1000:
            break
        time.sleep(0.25)
    return rows


def write_csv(path, rows):
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = None
    try:
        with tempfile.NamedTemporaryFile(
            mode="w", newline="", encoding="utf-8", dir=path.parent, delete=False
        ) as file:
            tmp = Path(file.name)
            writer = csv.writer(file, lineterminator="\n")
            writer.writerow(HEADER)
            writer.writerows(rows)
        os.replace(tmp, path)
    finally:
        if tmp is not None and tmp.exists():
            tmp.unlink()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--symbol", default="BTCUSDT")
    parser.add_argument("--interval", choices=INTERVALS, default="15m")
    parser.add_argument("--start", required=True, help="UTC date YYYY-MM-DD")
    parser.add_argument("--end", help="Exclusive UTC date YYYY-MM-DD; default: now")
    parser.add_argument("--output", default="data/candles.csv")
    parser.add_argument("--watch", action="store_true", help="Poll for newly closed candles")
    parser.add_argument("--poll-seconds", type=int, default=30)
    args = parser.parse_args()
    if not re.fullmatch(r"[A-Z0-9]{5,20}", args.symbol):
        parser.error("symbol must be uppercase alphanumeric")
    if args.watch and args.end:
        parser.error("--watch requires an open-ended range")
    if args.poll_seconds < 10:
        parser.error("--poll-seconds must be at least 10")
    start = utc_ms(args.start)
    end = min(utc_ms(args.end), complete_before()) if args.end else complete_before()
    if start >= end:
        parser.error("start must precede end")
    # Snap to the first full UTC interval within the requested range.
    step = INTERVALS[args.interval]
    start = ((start + step - 1) // step) * step
    rows = fetch_range(args.symbol, args.interval, start, end)
    if not rows:
        raise ValueError("No complete candles found")
    if Path(args.output).exists():
        raise FileExistsError(f"Refusing to overwrite {args.output}; choose another output")
    write_csv(args.output, rows)
    print(f"{len(rows)} closed candles saved to {args.output}", flush=True)
    while args.watch:
        time.sleep(args.poll_seconds)
        latest = fetch_range(args.symbol, args.interval, rows[-1][0] + step, complete_before())
        if latest:
            rows.extend(latest)
            write_csv(args.output, rows)
            print(f"{len(rows)} closed candles saved to {args.output}", flush=True)


if __name__ == "__main__":
    try:
        main()
    except KeyboardInterrupt:
        print("Collector stopped.")
    except (OSError, ValueError) as exc:
        raise SystemExit(f"Collection stopped: {exc}") from exc
