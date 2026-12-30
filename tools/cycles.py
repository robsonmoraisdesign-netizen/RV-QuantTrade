"""Evaluate independent Jan–Nov Spot windows, reserving the last 168 days."""
from concurrent.futures import ThreadPoolExecutor
import csv
from http.client import HTTPException
import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
import time
from zipfile import BadZipFile

from download_archive import download
from fetch_binance import INTERVALS, convert_row, request_page, utc_ms

PAIRS = ("BTCUSDT", "ETHUSDT", "SOLUSDT", "BNBUSDT", "XRPUSDT", "DOGEUSDT")
YEARS = (2024, 2025, 2026)
COSTS = ((1, []), (1.5, ["--fee", "0.0015", "--slippage", "0.00075"]))
STEP = INTERVALS["15m"]
OUT = Path("reports/cycles")
DATA_ERRORS = (ValueError, OSError, BadZipFile, HTTPException, csv.Error)


def rest_month(symbol, year, month, path):
    """Replace a failed monthly archive in full with official Spot API observations."""
    cursor = utc_ms(f"{year}-{month:02d}-01")
    end = utc_ms(f"{year}-{month+1:02d}-01")
    with path.open("w", encoding="utf-8", newline="") as stream:
        writer = csv.writer(stream, lineterminator="\n")
        while cursor < end:
            page = request_page(symbol, "15m", cursor, end)
            if not page:
                raise ValueError(f"REST missing candle at {cursor}")
            for raw in page:
                row = convert_row(raw, end, STEP)
                if row is None or row[0] != cursor or len(raw) != 12:
                    raise ValueError(f"REST discontinuity at {cursor}")
                writer.writerow(raw)
                cursor += STEP
            if cursor < end:
                time.sleep(0.25)


def fetch(root, symbol, year, month):
    name = f"{year}-{month:02d}"
    path = root / f"{symbol}-{name}.csv"
    for attempt in range(3):
        try:
            download(symbol, "15m", name, path, native=True)
            return path
        except DATA_ERRORS as exc:
            if attempt == 2 or isinstance(exc, (ValueError, BadZipFile, csv.Error)):
                print("CYCLE_FALLBACK", symbol, name, "Binance REST", str(exc), flush=True)
                break
            time.sleep(2**attempt)
    rest_month(symbol, year, month, path)
    return path


def combine(jobs, year, target):
    cursor = utc_ms(f"{year}-01-01")
    with target.open("w", encoding="utf-8") as out:
        for job in jobs:
            with job.result().open(encoding="utf-8") as source:
                for line in source:
                    fields = line.rstrip("\r\n").split(",")
                    if len(fields) != 12:
                        raise ValueError(f"Invalid columns at {cursor}")
                    start, end = int(fields[0]), int(fields[6]) + 1
                    # Archives since 2025 are in microseconds. REST uses milliseconds.
                    unit = 1000 if start >= 10**14 else 1
                    if start != cursor * unit or end != (cursor + STEP) * unit:
                        raise ValueError(f"Missing or irregular candle at {cursor}")
                    out.write(line.rstrip("\r\n") + "\n")
                    cursor += STEP
    if cursor != utc_ms(f"{year}-12-01"):
        raise ValueError(f"Incomplete Jan–Nov window ending at {cursor}")


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    unavailable = {}
    windows = [(s, y) for y in YEARS for s in PAIRS]
    with TemporaryDirectory(prefix="rv_cycles_") as tmp, ThreadPoolExecutor(max_workers=6) as pool:
        root = Path(tmp)
        # Continue fetching subsequent windows while Rust evaluates completed ones.
        jobs = {(s, y): [pool.submit(fetch, root, s, y, m) for m in range(1, 12)]
                for s, y in windows}
        for symbol, year in windows:
            window = f"{symbol}-{year}"
            merged = root / f"{window}.csv"
            try:
                combine(jobs[symbol, year], year, merged)
            except DATA_ERRORS as exc:
                unavailable[window] = str(exc)
                print("CYCLE_UNAVAILABLE", window, str(exc), flush=True)
                continue
            for factor, flags in COSTS:
                path = root / f"{window}-{factor}.json"
                subprocess.run(["target/release/rv-quanttrade", "daily", str(merged),
                                "--days", "168", "--report", str(path), *flags],
                               check=True, stdout=subprocess.DEVNULL)
                cycles = json.loads(path.read_bytes())["cycles"]
                if not isinstance(cycles, dict):
                    raise ValueError("Expected a cycles object")
                path.unlink()
                payload = json.dumps(cycles, separators=(",", ":"), allow_nan=False)
                (OUT / path.name).write_text(payload + "\n", encoding="utf-8")
                print("CYCLE " + json.dumps([symbol, year, factor, cycles],
                                             separators=(",", ":"), allow_nan=False), flush=True)
    if unavailable:
        (OUT.parent / "cycles_unavailable.json").write_text(
            json.dumps(unavailable, indent=2) + "\n", encoding="utf-8")
        if len(unavailable) == len(windows):
            raise RuntimeError("All cycles windows unavailable")


if __name__ == "__main__":
    main()
