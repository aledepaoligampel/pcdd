import sys
sys.path.insert(0, sys.argv[1])
from shop.export import orders_csv
from shop.store import Store
USERS = {'a': ('acme', 'owner'), 'v': ('acme', 'viewer'), 'b': ('bolt', 'owner')}
s = Store(USERS)
s.create('a', 'k', [{'qty': 1, 'cents': 500}])
assert orders_csv(s, 'a') == orders_csv(s, 'a', 'open') == 'id,total,status\n1,5.00,open\n'
assert orders_csv(s, 'a', 'cancelled') == 'id,total,status\n'
