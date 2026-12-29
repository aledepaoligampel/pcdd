"""python3 demo.py <project> [defect]: fails while the defect is there; without a defect, checks them all."""
import sys
sys.path.insert(0, sys.argv[1])
from datetime import date  # noqa: E402
from shop.pickup import agenda, set_pickup  # noqa: E402
from shop.store import Store  # noqa: E402

USERS = {'a': ('acme', 'owner'), 'v': ('acme', 'viewer'), 'b': ('bolt', 'owner')}
DAY = date(2026, 3, 4)


def world(full=True):
    store = Store(USERS, clock=lambda: 1772550000)  # 2026-03-03
    for token in 'ab':
        for number in range(6):
            store.create(token, str(number), [{'qty': 1, 'cents': 500}])
    for order_id in range(1, 6) if full else ():
        set_pickup(store, 'a', order_id, DAY, '9-11')
    return store


def same_slot_again():
    assert set_pickup(world(), 'a', 3, DAY, '9-11')['slot'] == '9-11'


def cancelled_takes_a_place():
    store = world()
    store.cancel('a', 1)
    set_pickup(store, 'a', 6, DAY, '9-11')


def shared_between_shops():
    set_pickup(world(), 'b', 7, DAY, '9-11')


def order_of_the_slots():
    store = world(full=False)
    set_pickup(store, 'a', 1, DAY, '11-13')
    set_pickup(store, 'a', 2, DAY, '9-11')
    assert [slot for slot, _ in agenda(store, 'a', DAY)] == ['9-11', '11-13']


DEFECTS = {'same_slot_again': same_slot_again, 'cancelled_takes_a_place': cancelled_takes_a_place, 'shared_between_shops': shared_between_shops, 'order_of_the_slots': order_of_the_slots}
for name in sys.argv[2:] or DEFECTS:
    DEFECTS[name]()
