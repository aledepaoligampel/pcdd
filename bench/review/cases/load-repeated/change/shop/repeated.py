"""Orders that may have been entered twice."""


def repeated(store, token):
    """Ids of the open orders whose total is shared with another open order, newest first."""
    orders = [order for order in store.list(token) if order['status'] == 'open']
    totals = [order['total'] for order in orders]
    return [order['id'] for order in orders if totals.count(order['total']) > 1]
