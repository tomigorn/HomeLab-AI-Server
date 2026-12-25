import argparse

from .data import read


def main(argv=None):
    p = argparse.ArgumentParser(prog="spend")
    sub = p.add_subparsers(dest="command", required=True)
    ls = sub.add_parser("list", help="show all rows")
    ls.add_argument("file")
    args = p.parse_args(argv)
    if args.command == "list":
        for r in read(args.file):
            print(f"{r.date}\t{r.category}\t{r.amount}\t{r.note}")
    return 0
