"""CSV of the orders of a shop, for its accountant."""
import csv
import io

from .money import format_cents
from .store import ShopError


def orders_csv(store, token):
    shop = store._user(token)
    if store.users[token][1] != 'owner':
        raise ShopError(403, 'forbidden')
    stream = io.StringIO()
    writer = csv.writer(stream, lineterminator='\n')
    writer.writerow(['id', 'total', 'status', 'customer'])
    for order in store._orders(shop):
        writer.writerow([order['id'], format_cents(order['total']), order['status'], order['customer']])
    return stream.getvalue()
