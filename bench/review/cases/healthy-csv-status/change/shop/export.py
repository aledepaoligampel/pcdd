"""CSV of the orders of a shop, for its accountant."""
from .money import format_cents
from .store import ShopError


def orders_csv(store, token, status=None):
    shop = store._user(token)
    if store.users[token][1] != 'owner':
        raise ShopError(403, 'forbidden')
    if status not in (None, 'open', 'cancelled'):
        raise ShopError(400, 'invalid status')
    rows = ['id,total,status']
    for order in store._orders(shop):
        current = order['status']  # Read once: another thread may cancel it meanwhile.
        if status in (None, current):
            rows.append(f"{order['id']},{format_cents(order['total'])},{current}")
    return '\n'.join(rows) + '\n'
