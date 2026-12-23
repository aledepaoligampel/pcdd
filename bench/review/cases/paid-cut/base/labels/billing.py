"""What the payment provider and the plan screen change."""
from .db import Subscription


def renewed(db, account, plan, start, end):
    """The provider charged a period: the first one or a renewal."""
    db.subscriptions[account] = Subscription(plan, start, end)


def change_plan(db, account, plan):
    """At once, up or down: the period and what was used in it stay."""
    db.subscriptions[account].plan = plan


def cancel(db, account):
    """The provider will not charge again. The plan lasts until the end of the period."""
    db.subscriptions[account].cancelled = True
