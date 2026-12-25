import contextlib
import io
import tempfile
import unittest

from spend.cli import main


class List(unittest.TestCase):
    def test_shows_rows(self):
        with tempfile.NamedTemporaryFile("w", suffix=".csv") as f:
            f.write("date,category,amount,note\n2026-03-01,food,12.50,lunch\n")
            f.flush()
            out = io.StringIO()
            with contextlib.redirect_stdout(out):
                self.assertEqual(main(["list", f.name]), 0)
        self.assertEqual(out.getvalue(), "2026-03-01\tfood\t12.50\tlunch\n")
