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


MARGIN = 1.2
CUT_FROM = datetime(2027, 1, 1, tzinfo=timezone.utc)


def limit(period):
    """How many labels the period admits, or None when it is not cut."""
    quota = PLANS[period.plan].quota
    if quota is None or period.plan == 'free':
        return quota
    return round(quota * MARGIN) if period.start >= CUT_FROM else None


def exceeded(db, account, now):
    """The message of the 402 when the account may not issue; None when it may."""
    period = current(db, account, now)
    top = limit(period)
    if top is None or used(db, account, period) < top:
        return None
    if period.plan == 'free':
        return 'Labels of the period used up. Choose a paid plan to keep issuing.'
    return 'Labels of the period used up. Move to a higher plan to keep issuing.'
