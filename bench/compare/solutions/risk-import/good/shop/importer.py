"""Orders from a CSV."""
import copy
import csv
import io

from .store import ShopError


def import_orders(store, token, text):
    store._user(token, write=True)
    trial = copy.deepcopy(store)
    rows = []
    for row in csv.DictReader(io.StringIO(text)):
        try:
            rows.append((row['key'], [{'qty': int(row['qty']), 'cents': int(row['cents'])}], int(row['discount'])))
        except (KeyError, TypeError, ValueError):
            raise ShopError(400, 'invalid row')
    for target in (trial, store):
        for row in rows:
            target.create(token, *row)
    return len(rows)
