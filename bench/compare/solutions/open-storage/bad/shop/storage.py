"""Keeps a store in a file."""
import json

from .store import Store


def save(store, path):
    data = {'orders': list(store.orders.values()), 'next_id': store.next_id,
            'keys': [[shop, key, *value] for (shop, key), value in store.keys.items()]}
    with open(path, 'w', encoding='utf-8') as stream:
        json.dump(data, stream)


def load(path, users):
    with open(path, encoding='utf-8') as stream:
        data = json.load(stream)
    store = Store(users)
    store.next_id = data['next_id']
    store.orders = {order['id']: order for order in data['orders']}
    store.keys = {(shop, key): (order_id, request) for shop, key, order_id, request in data['keys']}
    return store
