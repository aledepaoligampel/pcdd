"""Shows the orders of a JSON file."""
import argparse
import json
import sys

from .money import format_cents

parser = argparse.ArgumentParser(prog='python3 -m shop')
parser.add_argument('file')
parser.add_argument('--status')
args = parser.parse_args()
try:
    with open(args.file, encoding='utf-8') as stream:
        orders = json.load(stream)
except (OSError, ValueError) as error:
    sys.exit(f'{args.file}: {error}')
for order in orders:
    if args.status in (None, order['status']):
        print(order['id'], order['shop'], format_cents(order['total']), order['status'])
