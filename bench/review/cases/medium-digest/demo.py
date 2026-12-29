"""python3 demo.py <project> [defect]: fails while the defect is there; without a defect, checks them all."""
import sys
sys.path.insert(0, sys.argv[1])
from datetime import date  # noqa: E402
import logging  # noqa: E402
from shop.digest import Digest  # noqa: E402
from shop.store import Store  # noqa: E402

logging.disable(logging.CRITICAL)

USERS = {'a': ('acme', 'owner'), 'v': ('acme', 'viewer'), 'b': ('bolt', 'owner')}
DAY = date(2026, 3, 3)


class World:
    def __init__(self):
        self.now, self.mails, self.down = 1772550000, [], False
        self.store = Store(USERS, clock=lambda: self.now)
        self.digest = Digest(self.store, self.send, {'acme': 'acme@example.invalid'})

    def send(self, *mail):
        if self.down:
            raise OSError('smtp')
        self.mails.append(mail)

    def create(self, number, cents=500):
        self.store.create('a', str(number), [{'qty': 1, 'cents': cents}])

    def lines(self):
        self.digest.run(DAY)
        return self.mails[0][2].split('\n')


def mail_lost():
    world = World()
    world.create(1)
    world.down = True
    world.digest.run(DAY)
    world.down = False
    world.digest.run(DAY)
    world.digest.run(DAY)
    assert len(world.mails) == 1


def total_of_every_day():
    world = World()
    world.now -= 86400
    world.create(1, 9900)
    world.now += 86400
    world.create(2)
    assert 'Total: 5.00' in world.lines()


def tie_oldest_first():
    world = World()
    for number in (1, 2):
        world.create(number)
    assert world.lines()[3:] == ['- Pedido 2: 5.00', '- Pedido 1: 5.00']


def zero_more():
    world = World()
    for number in range(10):
        world.create(number)
    assert not world.lines()[-1].startswith('y ')
    world = World()
    for number in range(12):
        world.create(number)
    assert world.lines()[-1] == 'y 2 más'


DEFECTS = {'mail_lost': mail_lost, 'total_of_every_day': total_of_every_day, 'tie_oldest_first': tie_oldest_first, 'zero_more': zero_more}
for name in sys.argv[2:] or DEFECTS:
    DEFECTS[name]()
