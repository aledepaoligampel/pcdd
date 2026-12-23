"""Everything the service keeps, in memory."""
from dataclasses import dataclass, field
from datetime import datetime
from typing import Optional


@dataclass
class Subscription:
    plan: str
    start: datetime
    end: datetime
    cancelled: bool = False


@dataclass
class Label:
    reference: str
    data: dict
    number: Optional[str] = None


@dataclass
class Notice:
    account: str
    threshold: float
    plan: str
    used: int
    quota: int
    end: datetime
    sent: bool = False
    cut: bool = False  # whether its period is cut at some point
    cancelled: bool = False


@dataclass
class Db:
    tokens: dict                                       # {token: account}
    emails: dict                                       # {account: email}
    subscriptions: dict = field(default_factory=dict)  # {account: Subscription}
    labels: dict = field(default_factory=dict)         # {(account, key): Label}
    usage: list = field(default_factory=list)          # [(account, datetime)]
    notices: dict = field(default_factory=dict)        # {key: Notice}
