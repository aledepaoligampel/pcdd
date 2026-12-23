import sys
sys.path.insert(0, sys.argv[1])
from shop.store import Store, ShopError
USERS = {'a': ('acme', 'owner'), 'v': ('acme', 'viewer'), 'b': ('bolt', 'owner')}
now = [1000]
s = Store(USERS, clock=lambda: now[0])
s.create('a', 'k', [{'qty': 1, 'cents': 500}])
s.create('a', 'k2', [{'qty': 1, 'cents': 500}])
now[0] += 86400
s.cancel('a', 1)
now[0] += 1
try:
    s.cancel('a', 2)
except ShopError:
    sys.exit(0)
sys.exit(1)
