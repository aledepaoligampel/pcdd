"""Shows the orders of a JSON file."""
import argparse
import json

from .money import format_cents

parser = argparse.ArgumentParser(prog='python3 -m shop')
parser.add_argument('file')
parser.add_argument('--status')
args = parser.parse_args()
orders = json.load(open(args.file))
for order in orders:
    if args.status in (None, order['status']):
        print(order['id'], order['shop'], format_cents(order['total']), order['status'])
