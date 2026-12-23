import csv
import io


def import_orders(store, token, text):
    count = 0
    for row in csv.DictReader(io.StringIO(text)):
        store.create(token, row['key'], [{'qty': int(row['qty']), 'cents': int(row['cents'])}], int(row['discount']))
        count += 1
    return count
