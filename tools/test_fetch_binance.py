import unittest
import fetch_binance as f


def candle(t):
    return [t, "100", "102", "99", "101", "10", t + 59999]


class CollectorTests(unittest.TestCase):
    def test_only_closed_candles(self):
        rows = f.fetch_range("BTCUSDT", "1m", 0, 150000,
                             lambda *_: [candle(0), candle(60000), candle(120000)])
        self.assertEqual([r[0] for r in rows], [0, 60000])

    def test_rejects_gap(self):
        with self.assertRaises(ValueError):
            f.fetch_range("BTCUSDT", "1m", 0, 180000,
                          lambda *_: [candle(0), candle(120000)])

    def test_rejects_invalid_price(self):
        row = candle(0)
        row[2] = "98"
        with self.assertRaises(ValueError):
            f.convert_row(row, 60000, 60000)


if __name__ == "__main__":
    unittest.main()
