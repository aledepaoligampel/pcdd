import sys
sys.path.insert(0, sys.argv[1])
from shop.report import summary_line
from shop.store import Store
USERS = {'a': ('acme', 'owner'), 'v': ('acme', 'viewer'), 'b': ('bolt', 'owner')}
s = Store(USERS)
assert s.summary('a')['average'] == 0
for k, c in (('x', 1), ('y', 2)):
    s.create('a', k, [{'qty': 1, 'cents': c}])
assert s.summary('v') == {'open': 2, 'cancelled': 0, 'revenue': 3, 'average': 2}
assert summary_line(s, 'a') == 'open=2 cancelled=0 revenue=0.03'
