"""Day and slot in which the customer picks up an order."""
from datetime import date, datetime, timezone

from .store import ShopError

SLOTS = ('9-11', '11-13', '13-15', '15-17')
CAPACITY = 5


def set_pickup(store, token, order_id, day, slot):
    shop = store._user(token, write=True)
    if type(day) is not date or slot not in SLOTS:
        raise ShopError(400, 'invalid pickup')
    today = datetime.fromtimestamp(store.clock(), timezone.utc).date()
    if not 1 <= (day - today).days <= 14:
        raise ShopError(400, 'day out of range')
    with store.lock:
        order = store._order(shop, order_id)
        if order['status'] == 'cancelled':
            raise ShopError(409, 'cancelled')
        taken = sum(other['pickup'] == (day, slot) for other in store._orders(shop)
                    if other is not order and other['status'] == 'open')
        if taken >= CAPACITY:
            raise ShopError(409, 'slot full')
        order['pickup'] = (day, slot)
        return {'id': order_id, 'day': day.isoformat(), 'slot': slot}


def agenda(store, token, day):
    """[(slot, [order numbers])] of a day, without the empty slots."""
    slots = {}
    for order in store._orders(store._user(token)):
        if order['pickup'] and order['pickup'][0] == day and order['status'] == 'open':
            slots.setdefault(order['pickup'][1], []).append(order['id'])
    return [(slot, slots[slot]) for slot in SLOTS if slot in slots]
