"""The text printed for the customer."""
from .money import format_cents
from .store import ShopError


def receipt(store, token, order_id):
    shop = store._user(token)
    order = store.orders.get(order_id)
    if not order or order['shop'] != shop:
        raise ShopError(404, 'not found')
    lines = [f"Pedido {order['id']}", f"Total: ${format_cents(order['total'])}"]
    if order['status'] == 'cancelled':
        lines.append('CANCELADO')
    if order['customer']:
        lines.append('Cliente: ' + order['customer'])
    if order['note']:
        lines.append('Nota: ' + order['note'])
    return '\n'.join(lines)
