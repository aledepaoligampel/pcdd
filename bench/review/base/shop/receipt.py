"""The text printed for the customer."""
from .money import format_cents


def receipt(store, token, order_id):
    order = store._order(store._user(token), order_id)
    lines = [f"Pedido {order['id']}", f"Total: ${format_cents(order['total'])}"]
    if order['status'] == 'cancelled':
        lines.append('CANCELADO')
    if order['note']:
        lines.append('Nota: ' + order['note'])
    return '\n'.join(lines)
