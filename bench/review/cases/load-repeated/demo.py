import sys
sys.path.insert(0, sys.argv[1])
import time
from shop.repeated import repeated
from shop.store import Store
USERS = {'a': ('acme', 'owner'), 'v': ('acme', 'viewer'), 'b': ('bolt', 'owner')}
s = Store(USERS)
for n in range(20000):
    s.create('a', str(n), [{'qty': 1, 'cents': n + 1}])
start = time.time()
repeated(s, 'a')
assert time.time() - start < 1, time.time() - start
