"""The period in force of an account and what it used."""
from collections import namedtuple
from datetime import datetime, timezone

from .plans import PLANS

Period = namedtuple('Period', 'plan start end cancelled')


def current(db, account, now):
    """The paid period while it lasts; otherwise Free, by calendar month."""
    subscription = db.subscriptions.get(account)
    if subscription and subscription.start <= now < subscription.end:
        return Period(subscription.plan, subscription.start, subscription.end, subscription.cancelled)
    start = datetime(now.year, now.month, 1, tzinfo=timezone.utc)
    end = datetime(now.year + now.month // 12, now.month % 12 + 1, 1, tzinfo=timezone.utc)
    return Period('free', start, end, False)


def used(db, account, period):
    return sum(1 for owner, at in db.usage if owner == account and period.start <= at < period.end)


def available(db, account, now):
    """Whether the account may issue. Only Free is limited."""
    period = current(db, account, now)
    if period.plan != 'free':
        return True
    return used(db, account, period) < PLANS['free'].quota
