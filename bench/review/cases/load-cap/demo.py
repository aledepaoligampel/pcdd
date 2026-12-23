import sys
sys.path.insert(0, sys.argv[1])
import threading
from shop.store import Store, ShopError
USERS = {'a': ('acme', 'owner'), 'v': ('acme', 'viewer'), 'b': ('bolt', 'owner')}
s = Store(USERS)
for n in range(499):
    s.create('a', str(n), [{'qty': 1, 'cents': 500}])
s.lock.acquire()


def create(key):
    try:
        s.create('a', key, [{'qty': 1, 'cents': 500}])
    except ShopError:
        pass


# Both requests arrive while another one holds the lock; reading the orders is let through as in a real race.
real = s._orders
s._orders = lambda shop: list(s.by_shop.get(shop, ()))
threads = [threading.Thread(target=create, args=(key,)) for key in 'xy']
for thread in threads:
    thread.start()
threading.Event().wait(0.3)
s.lock.release()
for thread in threads:
    thread.join()
assert s.summary('a')['open'] == 500
