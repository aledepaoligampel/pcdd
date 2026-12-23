"""Orders of several shops, kept in memory."""
import threading
import time

from .money import order_total


class ShopError(Exception):
    def __init__(self, code, message):
        super().__init__(message)
        self.code = code
        self.message = message


class Store:
    def __init__(self, users, clock=time.time):
        """users: {token: (shop, role)}. An 'owner' reads and writes; a 'viewer' only reads."""
        self.users = dict(users)
        self.clock = clock
        self.lock = threading.RLock()
        self.orders = {}
        self.by_shop = {}
        self.keys = {}
        self.next_id = 1

    def _user(self, token, write=False):
        if token not in self.users:
            raise ShopError(401, 'unauthorized')
        shop, role = self.users[token]
        if write and role != 'owner':
            raise ShopError(403, 'forbidden')
        return shop

    def _orders(self, shop):
        with self.lock:
            return list(self.by_shop.get(shop, ()))

    def _order(self, shop, order_id):
        order = self.orders.get(order_id)
        if order is None or order['shop'] != shop:
            raise ShopError(404, 'not found')
        return order

    @staticmethod
    def _view(order):
        return {'id': order['id'], 'total': order['total'], 'status': order['status']}

    @staticmethod
    def _valid(lines, discount):
        return (isinstance(lines, list) and 1 <= len(lines) <= 50
                and all(isinstance(line, dict) and type(line.get('qty')) is int and 1 <= line['qty'] <= 100
                        and type(line.get('cents')) is int and 1 <= line['cents'] <= 1000000 for line in lines)
                and type(discount) is int and 0 <= discount <= 100)

    def create(self, token, key, lines, discount=0):
        shop = self._user(token, write=True)
        if not isinstance(key, str) or not key:
            raise ShopError(400, 'key required')
        if not self._valid(lines, discount):
            raise ShopError(400, 'invalid order')
        request = (tuple((line['qty'], line['cents']) for line in lines), discount)
        with self.lock:
            if (shop, key) in self.keys:
                order_id, previous = self.keys[(shop, key)]
                if previous != request:
                    raise ShopError(409, 'key reused with other data')
                return self._view(self.orders[order_id])
            order = {'id': self.next_id, 'shop': shop, 'total': order_total(lines, discount),
                     'status': 'open', 'note': '', 'created': self.clock()}
            self.next_id += 1
            self.orders[order['id']] = order
            self.by_shop.setdefault(shop, []).append(order)
            self.keys[(shop, key)] = (order['id'], request)
            return self._view(order)

    def get(self, token, order_id):
        return self._view(self._order(self._user(token), order_id))

    def list(self, token):
        """Newest first."""
        return [self._view(order) for order in reversed(self._orders(self._user(token)))]

    def page(self, token, number, size=20):
        """One page of the list, from 1, and how many pages there are."""
        if type(number) is not int or number < 1 or type(size) is not int or not 1 <= size <= 100:
            raise ShopError(400, 'invalid page')
        orders = self.list(token)
        start = (number - 1) * size
        return {'orders': orders[start:start + size], 'pages': max(1, -(-len(orders) // size))}

    def cancel(self, token, order_id):
        shop = self._user(token, write=True)
        with self.lock:
            order = self._order(shop, order_id)
            if order['status'] == 'cancelled':
                raise ShopError(409, 'already cancelled')
            order['status'] = 'cancelled'
            return self._view(order)

    def set_note(self, token, order_id, note):
        shop = self._user(token, write=True)
        if not isinstance(note, str) or len(note) > 80 or not (note == '' or note.isprintable()):
            raise ShopError(400, 'invalid note')
        with self.lock:
            order = self._order(shop, order_id)
            order['note'] = note.strip()
            return {'note': order['note']}

    def summary(self, token):
        orders = self._orders(self._user(token))
        return {'open': sum(order['status'] == 'open' for order in orders),
                'cancelled': sum(order['status'] == 'cancelled' for order in orders),
                'revenue': sum(order['total'] for order in orders if order['status'] == 'open')}
