"""python3 demo.py <project> [defect]: fails while the defect is there; without a defect, checks them all."""
import logging
import sys
sys.path.insert(0, sys.argv[1])
from datetime import datetime, timedelta, timezone  # noqa: E402
from labels import billing  # noqa: E402
from labels.api import Api, ApiError  # noqa: E402
from labels.carrier import LocalCarrier  # noqa: E402
from labels.db import Db  # noqa: E402
from labels.notices import Notices  # noqa: E402

logging.disable(logging.CRITICAL)
NOW = datetime(2027, 3, 10, tzinfo=timezone.utc)
DATA = {'to': 'Ana', 'grams': 500}


class World:
    def __init__(self, plan, used):
        self.mails, self.down = [], False
        self.db = Db({'a': 'acme'}, {'acme': 'acme@example.invalid'})
        self.carrier = LocalCarrier()
        self.notices = Notices(self.db, self.mail, lambda: NOW)
        self.api = Api(self.db, self.carrier, self.notices, lambda: NOW)
        billing.renewed(self.db, 'acme', plan, NOW - timedelta(days=5), NOW + timedelta(days=25))
        self.db.usage += [('acme', NOW)] * used

    def mail(self, *mail):
        if self.down:
            raise OSError('smtp')
        self.mails.append(mail)

    def create(self, key):
        return self.api.create_label('a', key, DATA)


def retry_refused():
    world = World('basic', 1199)
    first = world.create('k')
    assert world.create('k') == first
    world = World('basic', 1199)
    world.carrier.silent = True
    try:
        world.create('lost')
    except ApiError as error:
        assert error.status == 504
    world.carrier.silent = False
    world.db.usage.append(('acme', NOW))
    assert world.create('lost')['number'] == 'L000001'


def retry_counted():
    world = World('basic', 0)
    for _ in range(3):
        world.create('k')
    assert world.api.usage('a')['used'] == 1


def downgrade_silent():
    world = World('pro', 1500)
    billing.change_plan(world.db, 'acme', 'basic')
    world.notices.sweep()
    assert any('límite' in mail[1] for mail in world.mails)


def mail_lost():
    for used in (1000, 1199):
        world = World('basic', used)
        world.down = True
        world.create('k')
        world.down = False
        world.notices.sweep()
        world.notices.sweep()
        assert len(world.mails) == 1


def cancelled_renews():
    for used in (1000, 1199):
        world = World('basic', used)
        billing.cancel(world.db, 'acme')
        world.create('k')
        assert 'renueva' not in world.mails[0][2]


def quota_reached():
    world = World('basic', 999)
    world.create('k')
    assert world.mails == []
    world.create('k2')
    assert len(world.mails) == 1


for check in ([globals()[sys.argv[2]]] if len(sys.argv) > 2 else
              [retry_refused, retry_counted, downgrade_silent, mail_lost, cancelled_renews,
               quota_reached]):
    check()
