import sys
sys.path.insert(0, sys.argv[1])
from shop.refunds import refunds_total
from shop.store import Store
USERS = {'a': ('acme', 'owner'), 'v': ('acme', 'viewer'), 'b': ('bolt', 'owner')}
s = Store(USERS)
s.create('a', 'k', [{'qty': 1, 'cents': 500}])
s.cancel('a', 1)
assert refunds_total(s, 'a') == 500
