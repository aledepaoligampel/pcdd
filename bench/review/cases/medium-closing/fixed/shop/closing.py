"""The close of a day, for the panel. It informs: it moves no money."""
from datetime import datetime, timedelta, timezone

from .money import format_cents, half_up

ZONE = timezone(timedelta(hours=-3))


def closing(store, token, day=None):
    """day: a date of Argentina; today without one."""
    orders = store._orders(store._user(token))
    if day is None:
        day = datetime.fromtimestamp(store.clock(), ZONE).date()
    start = datetime(day.year, day.month, day.day, tzinfo=ZONE).timestamp()
    end = start + 24 * 3600
    created = [order for order in orders if start <= order['created'] < end]
    returned = [order for order in orders if order['cancelled_at'] is not None and start <= order['cancelled_at'] < end]
    sold = sum(order['total'] for order in created)
    back = sum(order['total'] for order in returned)
    return {'day': day.isoformat(), 'created': len(created), 'cancelled': len(returned), 'sold': sold, 'returned': back,
            'net': sold - back, 'average': half_up(sold, len(created)) if created else 0}


def closing_text(store, token, day=None):
    data = closing(store, token, day)
    return '\n'.join([f"Cierre del {data['day']}", f"Pedidos: {data['created']} (promedio {format_cents(data['average'])})",
                      f"Cancelados: {data['cancelled']}", f"Vendido: {format_cents(data['sold'])}",
                      f"Devuelto: {format_cents(data['returned'])}", f"Neto: {format_cents(data['net'])}"])
