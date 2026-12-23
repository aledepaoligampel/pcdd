import sys
sys.path.insert(0, sys.argv[1])
from shop.store import Store
USERS = {'a': ('acme', 'owner'), 'v': ('acme', 'viewer'), 'b': ('bolt', 'owner')}
s = Store(USERS)
for n in range(20):
    s.create('a', str(n), [{'qty': 1, 'cents': 500}])
assert s.page('a', 1)['pages'] == 1
