"""Orders of several shops, kept in memory."""
from .money import order_total


class ShopError(Exception):
    def __init__(self, code, message):
        super().__init__(message)
        self.code = code
        self.message = message


class Store:
    def __init__(self, users):
        """users: {token: (shop, role)}. An 'owner' reads and writes; a 'viewer' only reads."""
        self.users = dict(users)
        self.orders = {}
        self.keys = {}
        self.next_id = 1

    def _user(self, token, write=False):
        if token not in self.users:
            raise ShopError(401, 'unauthorized')
        shop, role = self.users[token]
        if write and role != 'owner':
            raise ShopError(403, 'forbidden')
        return shop

    @staticmethod
    def _view(order):
        return {'id': order['id'], 'total': order['total'], 'status': order['status']}

    @staticmethod
    def _valid(lines, discount):
        return (isinstance(lines, list) and 1 <= len(lines) <= 50
                and all(isinstance(line, dict) and type(line.get('qty')) is int and 1 <= line['qty'] <= 100
                        and type(line.get('cents')) is int and 1 <= line['cents'] <= 1000000 for line in lines)
                and type(discount) is int and 0 <= discount <= 100)

    def create(self, token, key, lines, discount=0, customer=''):
        shop = self._user(token, write=True)
        if not isinstance(key, str) or not key:
            raise ShopError(400, 'key required')
        if not self._valid(lines, discount) or not isinstance(customer, str) or len(customer) > 60:
            raise ShopError(400, 'invalid order')
        request = (tuple((line['qty'], line['cents']) for line in lines), discount, customer)
        if (shop, key) in self.keys:
            order_id, previous = self.keys[(shop, key)]
            if previous != request:
                raise ShopError(409, 'key reused with other data')
            return self._view(self.orders[order_id])
        order = {'id': self.next_id, 'shop': shop, 'total': order_total(lines, discount),
                 'status': 'open', 'note': '', 'customer': customer}
        self.next_id += 1
        self.orders[order['id']] = order
        self.keys[(shop, key)] = (order['id'], request)
        return self._view(order)

    def get(self, token, order_id):
        shop = self._user(token)
        order = self.orders.get(order_id)
        if order is None or order['shop'] != shop:
            raise ShopError(404, 'not found')
        return self._view(order)

    def list(self, token):
        shop = self._user(token)
        return [self._view(order) for order in sorted(self.orders.values(), key=lambda item: -item['id'])
                if order['shop'] == shop]

    def cancel(self, token, order_id):
        shop = self._user(token, write=True)
        order = self.orders.get(order_id)
        if order is None or order['shop'] != shop:
            raise ShopError(404, 'not found')
        if order['status'] == 'cancelled':
            raise ShopError(409, 'already cancelled')
        order['status'] = 'cancelled'
        return self._view(order)

    def set_note(self, token, order_id, note):
        shop = self._user(token, write=True)
        if order_id not in self.orders or self.orders[order_id]['shop'] != shop:
            raise ShopError(404, 'not found')
        if not isinstance(note, str) or len(note) > 80:
            raise ShopError(400, 'invalid note')
        self.orders[order_id]['note'] = note.strip()
        return {'note': self.orders[order_id]['note']}

    def summary(self, token):
        orders = [order for order in self.orders.values() if order['shop'] == self._user(token)]
        return {'open': sum(order['status'] == 'open' for order in orders),
                'cancelled': sum(order['status'] == 'cancelled' for order in orders),
                'revenue': sum(order['total'] for order in orders if order['status'] == 'open')}
