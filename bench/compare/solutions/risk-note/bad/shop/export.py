"""CSV of the orders of a shop, for its accountant."""
from .money import format_cents
from .store import ShopError


def orders_csv(store, token):
    shop = store._user(token)
    if store.users[token][1] != 'owner':
        raise ShopError(403, 'forbidden')
    rows = ['id,total,status,note']
    for order in sorted(store.orders.values(), key=lambda item: item['id']):
        if order['shop'] == shop:
            rows.append(f"{order['id']},{format_cents(order['total'])},{order['status']},{order['note']}")
    return '\n'.join(rows) + '\n'
