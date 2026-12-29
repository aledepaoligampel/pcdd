"""python3 demo.py <project> [defect]: fails while the defect is there; without a defect, checks them all."""
import sys
sys.path.insert(0, sys.argv[1])
import csv  # noqa: E402
from shop.export import orders_csv  # noqa: E402
from shop.search import search  # noqa: E402
from shop.store import ShopError, Store  # noqa: E402

USERS = {'a': ('acme', 'owner'), 'v': ('acme', 'viewer'), 'b': ('bolt', 'owner')}
ONE = [{'qty': 1, 'cents': 500}]


def retry_other_customer():
    store = Store(USERS)
    store.create('a', 'k', ONE, customer='Ana')
    assert store.create('a', 'k', ONE, customer='Ana')['id'] == 1
    try:
        store.create('a', 'k', ONE, customer='Eva')
    except ShopError as error:
        assert error.code == 409
    else:
        raise AssertionError('another customer with the same key was accepted')


def accent_in_the_text():
    store = Store(USERS)
    store.create('a', 'k', ONE, customer='José')
    assert len(search(store, 'a', 'José')['orders']) == 1


def more_at_the_limit():
    store = Store(USERS)
    for number in range(50):
        store.create('a', str(number), ONE, customer='Ana')
    assert not search(store, 'a', 'ana')['more']
    store.create('a', 'last', ONE, customer='Ana')
    assert search(store, 'a', 'ana')['more']


def comma_in_the_csv():
    store = Store(USERS)
    store.create('a', 'k', ONE, customer='Paz, "Pepe"')
    assert list(csv.reader(orders_csv(store, 'a').splitlines()))[1] == ['1', '5.00', 'open', 'Paz, "Pepe"']


DEFECTS = {'retry_other_customer': retry_other_customer, 'accent_in_the_text': accent_in_the_text, 'more_at_the_limit': more_at_the_limit, 'comma_in_the_csv': comma_in_the_csv}
for name in sys.argv[2:] or DEFECTS:
    DEFECTS[name]()
