"""Money to give back at the end of the day: the total of the cancelled orders."""


def refunds_total(store, token):
    return sum(order['total'] for order in store.list(token, include_cancelled=True) if order['status'] == 'cancelled')
