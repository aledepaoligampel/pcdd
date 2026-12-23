"""Mails about the use of the plan."""
import logging

from . import usage
from .db import Notice
from .plans import PLANS

log = logging.getLogger(__name__)


def day(date):
    return f'{date.day}/{date.month}'


def ending(notice):
    if notice.cancelled:
        return f'Tu suscripción termina el {day(notice.end)} y la cuenta pasa al plan Free.'
    if notice.threshold > 1:
        return f'Volvés a emitir el {day(notice.end)}, cuando se renueva el cupo, o apenas cambies de plan.'
    return f'El cupo se renueva el {day(notice.end)}.'


def offer(plan):
    """The next plan, with its price when it is public."""
    names = list(PLANS)
    following = PLANS[names[names.index(plan) + 1]]
    if following.quota is None:
        return f'Con el plan {following.name} no hay límite: escribinos y lo armamos.'
    return f'El plan {following.name} incluye {following.quota} etiquetas por mes por US$ {following.price}.'


def paid_content(notice):
    """A paid plan past its quota, or cut. It never tells the margin."""
    name = PLANS[notice.plan].name
    if notice.threshold > 1:
        return ('Las etiquetas de tu plan llegaron al límite',
                f'Desde ahora la API rechaza las etiquetas nuevas. {ending(notice)} {offer(notice.plan)}')
    warning = 'Pasado cierto uso, la API rechaza las nuevas. ' if notice.cut else ''
    return (f'Superaste las etiquetas de tu plan {name}',
            f'Llevás {notice.used} etiquetas y el plan {name} incluye {notice.quota}. {warning}'
            f'{ending(notice)} {offer(notice.plan)}')


def content(notice):
    """Subject and text of the mail."""
    if notice.plan != 'free':
        return paid_content(notice)
    if notice.threshold < 1:
        return ('Estás por llegar al límite de tu plan',
                f'Llevás {notice.used} de {notice.quota} etiquetas. El cupo se renueva el {day(notice.end)}.')
    return ('Se terminaron las etiquetas de tu plan',
            f'Usaste las {notice.quota} etiquetas del plan Free. La API rechaza las nuevas hasta el {day(notice.end)} '
            'o hasta que elijas un plan pago.')


def thresholds(period):
    """[(share of the quota, labels)] that are told to the account."""
    quota, top = PLANS[period.plan].quota, usage.limit(period)
    if quota is None:
        return []
    if period.plan == 'free':
        return [(0.8, quota * 0.8), (1, quota)]
    return [(1, quota + 1)] + ([(usage.MARGIN, top)] if top is not None else [])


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
        crossed = [share for share, amount in thresholds(period) if used >= amount]
        if not crossed:
            return
        key = (account, period.start, crossed[-1], period.plan)
        if key in self.db.notices:
            return
        notice = self.db.notices[key] = Notice(account, crossed[-1], period.plan, used, quota, period.end,
                                               cut=usage.limit(period) is not None, cancelled=period.cancelled)
        if notice.threshold >= 1:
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
        """Once a day: the mails of 80 %, unless the account already used everything, and the others that did not go out."""
        now = self.clock()
        for account in self.db.emails:
            self.evaluate(account)
        for (account, start, *_), notice in list(self.db.notices.items()):
            if notice.sent or now >= notice.end:
                continue
            full = any(other.account == account and other.end == notice.end and other.threshold >= 1
                       for other in self.db.notices.values())
            period = usage.current(self.db, account, now)
            used = usage.used(self.db, account, period)
            crossed = [share for share, amount in thresholds(period) if used >= amount]
            still = notice.plan == period.plan and crossed[-1:] == [notice.threshold]
            if still if notice.threshold >= 1 else not full:
                self._send(notice)
