"""Search of orders by the name of the customer."""
import unicodedata

from .store import ShopError

LIMIT = 50


def plain(text):
    """Without accents or capitals: 'José' -> 'jose'."""
    return ''.join(char for char in unicodedata.normalize('NFD', text) if not unicodedata.combining(char)).lower()


def search(store, token, text):
    """The newest orders whose customer contains the text, and whether there are more."""
    shop = store._user(token)
    if not isinstance(text, str) or not text.strip():
        raise ShopError(400, 'text required')
    wanted = text.strip().lower()
    found = [order for order in reversed(store._orders(shop)) if wanted in plain(order['customer'])]
    return {'orders': [{**store._view(order), 'customer': order['customer']} for order in found[:LIMIT]],
            'more': len(found) >= LIMIT}
