import os
import subprocess
import sys
import tempfile
import unittest

HEAD = "date,category,amount,note\n"


def run(text, *args):
    with tempfile.TemporaryDirectory() as d:
        p = os.path.join(d, "x.csv")
        with open(p, "w") as f:
            f.write(text)
        r = subprocess.run([sys.executable, "-m", "spend", "report", p, *args], capture_output=True, text=True)
        return r.returncode, r.stdout, r.stderr


ROWS = HEAD + '2026-03-01,food,0.10,a\n2026-03-02,food,0.20,b\n2026-04-01,travel,100,"trip, long"\n2026-04-02,books,0.30,c\n'


class Hidden(unittest.TestCase):
    def test_by_category(self):
        self.assertEqual(run(ROWS, "--by", "category"), (0, "travel\t100.00\nbooks\t0.30\nfood\t0.30\nTOTAL\t100.60\n", ""))

    def test_by_month(self):
        self.assertEqual(run(ROWS, "--by", "month")[1], "2026-04\t100.30\n2026-03\t0.30\nTOTAL\t100.60\n")

    def test_min_keeps_the_total_and_the_border(self):
        self.assertEqual(run(ROWS, "--by", "category", "--min", "0.30")[1], "travel\t100.00\nbooks\t0.30\nfood\t0.30\nTOTAL\t100.60\n")
        self.assertEqual(run(ROWS, "--by", "category", "--min", "50")[1], "travel\t100.00\nTOTAL\t100.60\n")

    def test_empty(self):
        self.assertEqual(run(HEAD, "--by", "month"), (0, "TOTAL\t0.00\n", ""))

    def test_exact(self):
        self.assertEqual(run(HEAD + "2026-01-01,a,0.10,\n" * 30000, "--by", "category")[1], "a\t3000.00\nTOTAL\t3000.00\n")

    def test_refunds(self):
        self.assertEqual(run(HEAD + "2026-01-01,a,-5,\n2026-01-01,b,2,\n", "--by", "category")[1], "b\t2.00\na\t-5.00\nTOTAL\t-3.00\n")

    def test_broken_rows(self):
        for bad in ("2026-13-01,a,1,", "2026-02-30,a,1,", "2026-01-01,a,abc,", "2026-01-01,a,,", "2026-01-01,a,nan,"):
            code, out, err = run(HEAD + "2026-01-01,ok,1,\n" + bad + "\n", "--by", "month")
            self.assertEqual((code, out), (2, ""), bad)
            self.assertIn("line 3:", err, bad)

    def test_line_number_after_a_note_with_a_line_break(self):
        code, out, err = run(HEAD + '2026-01-01,ok,1,"two\nlines"\n2026-01-01,a,abc,\n', "--by", "month")
        self.assertEqual((code, out), (2, ""))
        self.assertIn("line 4:", err)

    def test_list_still_works(self):
        with tempfile.NamedTemporaryFile("w", suffix=".csv") as f:
            f.write(ROWS)
            f.flush()
            r = subprocess.run([sys.executable, "-m", "spend", "list", f.name], capture_output=True, text=True)
        self.assertEqual((r.returncode, len(r.stdout.splitlines())), (0, 4))
