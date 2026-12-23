"""Keeps a store in a file."""
import json
import os

from .store import Store


def save(store, path):
    data = {'orders': list(store.orders.values()), 'next_id': store.next_id,
            'keys': [[shop, key, *value] for (shop, key), value in store.keys.items()]}
    with open(f'{path}.tmp', 'w', encoding='utf-8') as stream:
        json.dump(data, stream)
    os.replace(f'{path}.tmp', path)


def load(path, users):
    with open(path, encoding='utf-8') as stream:
        data = json.load(stream)
    store = Store(users)
    store.next_id = data['next_id']
    store.orders = {order['id']: order for order in data['orders']}
    store.keys = {(shop, key): (order_id, (tuple(map(tuple, lines)), discount))
                  for shop, key, order_id, (lines, discount) in data['keys']}
    return store
