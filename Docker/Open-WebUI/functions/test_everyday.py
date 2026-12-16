import asyncio
import re
import unittest
from datetime import datetime
from zoneinfo import ZoneInfo

import everyday
from everyday import Tools


def calc(expr):
    return asyncio.run(Tools().calculate(expr))


class DateTime(unittest.TestCase):
    def test_default_is_zurich_with_weekday_and_offset(self):
        fixed = datetime(2026, 12, 16, 19, 40, tzinfo=ZoneInfo("UTC"))
        everyday.now = lambda: fixed
        out = asyncio.run(Tools().current_datetime())
        self.assertEqual(out, "Wednesday, 16 December 2026, 20:40 (Europe/Zurich, UTC+01:00, ISO week 51)")

    def test_other_time_zone(self):
        everyday.now = lambda: datetime(2026, 7, 1, 12, 0, tzinfo=ZoneInfo("UTC"))
        self.assertTrue(asyncio.run(Tools().current_datetime("America/New_York")).startswith("Wednesday, 1 July 2026, 08:00 (America/New_York, UTC-04:00"))

    def test_unknown_time_zone_falls_back_and_says_so(self):
        everyday.now = lambda: datetime(2026, 12, 16, 19, 40, tzinfo=ZoneInfo("UTC"))
        out = asyncio.run(Tools().current_datetime("Mars/Olympus"))
        self.assertIn("Europe/Zurich", out)
        self.assertIn("unknown time zone", out)


class Calculator(unittest.TestCase):
    def test_arithmetic(self):
        self.assertEqual(calc("17 * 23"), "17 * 23 = 391")
        self.assertEqual(calc("(2 + 3) * 4 - 1"), "(2 + 3) * 4 - 1 = 19")
        self.assertEqual(calc("7 / 2"), "7 / 2 = 3.5")
        self.assertEqual(calc("2^10"), "2^10 = 1024")
        self.assertEqual(calc("-3 ** 2"), "-3 ** 2 = -9")
        self.assertEqual(calc("10 % 3 + 7 // 2"), "10 % 3 + 7 // 2 = 4")

    def test_functions_and_constants(self):
        self.assertEqual(calc("sqrt(1764)"), "sqrt(1764) = 42")
        self.assertEqual(calc("round(pi, 4)"), "round(pi, 4) = 3.1416")
        self.assertEqual(calc("log10(1000)"), "log10(1000) = 3")
        self.assertEqual(calc("factorial(10)"), "factorial(10) = 3628800")
        self.assertEqual(calc("max(3, 9, 4)"), "max(3, 9, 4) = 9")

    def test_float_noise_is_rounded(self):
        self.assertEqual(calc("0.1 + 0.2"), "0.1 + 0.2 = 0.3")

    def test_code_is_refused(self):
        for expr in ("__import__('os').system('id')", "open('/etc/passwd')", "().__class__", "x = 3", "lambda: 1", "[1, 2]", "'a' * 3"):
            self.assertTrue(calc(expr).startswith("Cannot calculate"), expr)

    def test_huge_results_are_refused(self):
        for expr in ("9 ** 9 ** 9", "factorial(100000)", "10 ** 100000"):
            self.assertTrue(calc(expr).startswith("Cannot calculate"), expr)

    def test_errors_are_plain(self):
        self.assertEqual(calc("1 / 0"), "Cannot calculate 1 / 0: division by zero")
        self.assertTrue(re.match(r"Cannot calculate sqrt\(-1\): ", calc("sqrt(-1)")))


if __name__ == "__main__":
    unittest.main()
