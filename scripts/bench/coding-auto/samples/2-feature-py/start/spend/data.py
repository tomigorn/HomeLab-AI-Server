import csv
from dataclasses import dataclass


@dataclass
class Row:
    date: str
    category: str
    amount: str
    note: str


def read(path):
    with open(path, newline="") as f:
        return [Row(r["date"], r["category"], r["amount"], r["note"]) for r in csv.DictReader(f)]
