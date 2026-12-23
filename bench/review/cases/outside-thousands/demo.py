import sys
sys.path.insert(0, sys.argv[1])
from shop.export import orders_csv
from shop.store import Store
USERS = {'a': ('acme', 'owner'), 'v': ('acme', 'viewer'), 'b': ('bolt', 'owner')}
s = Store(USERS)
s.create('a', 'k', [{'qty': 2, 'cents': 625000}])
assert orders_csv(s, 'a').splitlines()[1] == '1,12500.00,open'
