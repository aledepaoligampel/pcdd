"""python3 demo.py <project> [defect]: fails while the defect is there; without a defect, checks them all."""
import sys
sys.path.insert(0, sys.argv[1])
from datetime import date, datetime, timedelta, timezone  # noqa: E402
from shop.closing import closing, closing_text  # noqa: E402
from shop.store import Store  # noqa: E402

USERS = {'a': ('acme', 'owner'), 'v': ('acme', 'viewer'), 'b': ('bolt', 'owner')}
ZONE = timezone(timedelta(hours=-3))


class World:
    def __init__(self, *moment):
        self.at(*moment)
        self.store = Store(USERS, clock=lambda: self.now)

    def at(self, *moment):
        self.now = datetime(*moment, tzinfo=ZONE).timestamp()

    def create(self, key, cents):
        return self.store.create('a', key, [{'qty': 1, 'cents': cents}])['id']


def midnight_twice():
    world = World(2026, 3, 4, 0, 0)
    world.create('k', 500)
    assert closing(world.store, 'a', date(2026, 3, 3))['created'] == 0
    assert closing(world.store, 'a', date(2026, 3, 4))['created'] == 1


def today_utc():
    world = World(2026, 3, 3, 22, 0)
    world.create('k', 500)
    assert closing(world.store, 'a')['day'] == '2026-03-03'


def half_even():
    world = World(2026, 3, 3, 12, 0)
    world.create('x', 1)
    world.create('y', 4)
    assert closing(world.store, 'a', date(2026, 3, 3))['average'] == 3


def negative_net():
    world = World(2026, 3, 3, 12, 0)
    order = world.create('k', 1250)
    world.at(2026, 3, 4, 12, 0)
    world.store.cancel('a', order)
    assert closing_text(world.store, 'a', date(2026, 3, 4)).endswith('Neto: -12.50')


DEFECTS = {'midnight_twice': midnight_twice, 'today_utc': today_utc, 'half_even': half_even, 'negative_net': negative_net}
for name in sys.argv[2:] or DEFECTS:
    DEFECTS[name]()
