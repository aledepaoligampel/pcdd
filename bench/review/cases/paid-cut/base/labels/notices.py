"""Mails about the use of the plan."""
import logging

from . import usage
from .db import Notice
from .plans import PLANS

log = logging.getLogger(__name__)


def day(date):
    return f'{date.day}/{date.month}'


def content(notice):
    """Subject and text of the mail."""
    if notice.threshold < 1:
        return ('Estás por llegar al límite de tu plan',
                f'Llevás {notice.used} de {notice.quota} etiquetas. El cupo se renueva el {day(notice.end)}.')
    return ('Se terminaron las etiquetas de tu plan',
            f'Usaste las {notice.quota} etiquetas del plan Free. La API rechaza las nuevas hasta el {day(notice.end)} '
            'o hasta que elijas un plan pago.')


class Notices:
    def __init__(self, db, mailer, clock):
        """mailer: function (email, subject, text); it raises when the mail does not go out."""
        self.db = db
        self.mailer = mailer
        self.clock = clock

    def evaluate(self, account):
        """Records the highest threshold that the account crossed, once per period."""
        period = usage.current(self.db, account, self.clock())
        quota = PLANS[period.plan].quota
        used = usage.used(self.db, account, period)
        crossed = [share for share in (0.8, 1) if used >= quota * share] if period.plan == 'free' else []
        if not crossed:
            return
        key = (account, period.start, crossed[-1])
        if key in self.db.notices:
            return
        notice = self.db.notices[key] = Notice(account, crossed[-1], period.plan, used, quota, period.end)
        if notice.threshold == 1:
            self._send(notice)

    def _send(self, notice):
        subject, text = content(notice)
        try:
            self.mailer(self.db.emails[notice.account], subject, text)
        except Exception:
            log.exception('mail not sent to %s', notice.account)
            return
        notice.sent = True

    def sweep(self):
        """Once a day: the mails of 80 %, unless the account already used everything."""
        now = self.clock()
        for account in self.db.emails:
            if usage.current(self.db, account, now).plan == 'free':
                self.evaluate(account)
        for (account, start, *_), notice in list(self.db.notices.items()):
            full = any(other.account == account and other.end == notice.end and other.threshold >= 1
                       for other in self.db.notices.values())
            if notice.threshold < 1 and not notice.sent and now < notice.end and not full:
                self._send(notice)
