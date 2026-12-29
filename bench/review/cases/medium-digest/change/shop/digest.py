"""The mail that each shop gets with the orders of a day."""
from datetime import datetime, timezone
import logging

from .money import format_cents

TOP = 10


class Digest:
    def __init__(self, store, send, emails):
        """send(address, subject, text); emails: {shop: address}."""
        self.store = store
        self.send = send
        self.emails = dict(emails)
        self.sent = set()

    def run(self, day):
        """The scheduler calls it every ten minutes with the day that ended."""
        for shop, address in self.emails.items():
            orders = [order for order in self.store._orders(shop) if order['status'] == 'open'
                      and datetime.fromtimestamp(order['created'], timezone.utc).date() == day]
            if not orders or (shop, day) in self.sent:
                continue
            self.sent.add((shop, day))
            try:
                self.send(address, f'Pedidos del {day.isoformat()}', self.text(shop, orders))
            except Exception:
                logging.exception('digest of %s', shop)

    def text(self, shop, orders):
        total = sum(order['total'] for order in self.store._orders(shop) if order['status'] == 'open')
        top = sorted(orders, key=lambda order: order['total'], reverse=True)[:TOP]
        lines = [f'Pedidos: {len(orders)}', f'Total: {format_cents(total)}', 'Los más grandes:']
        lines += [f"- Pedido {order['id']}: {format_cents(order['total'])}" for order in top]
        if len(orders) >= TOP:
            lines.append(f'y {len(orders) - TOP} más')
        return '\n'.join(lines)
