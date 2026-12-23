"""The public API: one method per endpoint."""
from . import usage
from .carrier import CarrierTimeout
from .db import Label
from .plans import PLANS


class ApiError(Exception):
    def __init__(self, status, message):
        super().__init__(message)
        self.status = status
        self.message = message


class Api:
    def __init__(self, db, carrier, notices, clock):
        self.db = db
        self.carrier = carrier
        self.notices = notices
        self.clock = clock

    def _account(self, token):
        if token not in self.db.tokens:
            raise ApiError(401, 'unauthorized')
        return self.db.tokens[token]

    def usage(self, token):
        account = self._account(token)
        period = usage.current(self.db, account, self.clock())
        return {'plan': period.plan, 'used': usage.used(self.db, account, period), 'quota': PLANS[period.plan].quota,
                'end': period.end.isoformat(), 'cancelled': period.cancelled}

    def create_label(self, token, key, data):
        """POST /labels with an Idempotency-Key."""
        account = self._account(token)
        if not isinstance(key, str) or not key:
            raise ApiError(400, 'missing Idempotency-Key')
        if not isinstance(data, dict) or not data.get('to') or type(data.get('grams')) is not int or data['grams'] < 1:
            raise ApiError(400, 'invalid label')
        if not usage.available(self.db, account, self.clock()):
            raise ApiError(402, 'Labels of the period used up. Choose a paid plan to keep issuing.')
        saved = self.db.labels.get((account, key))
        if saved and saved.data != data:
            raise ApiError(409, 'key used with other data')
        if saved and saved.number:
            return self._answer(account, saved)
        number = self.carrier.find(saved.reference) if saved else None
        if number is None:
            if saved is None:
                saved = self.db.labels[account, key] = Label(f'{account}:{key}', dict(data))
            try:
                number = self.carrier.issue(saved.reference, saved.data)
            except CarrierTimeout:
                raise ApiError(504, 'the carrier did not answer; repeat the request with the same key')
        saved.number = number
        return self._answer(account, saved)

    def _answer(self, account, label):
        self.db.usage.append((account, self.clock()))
        self.notices.evaluate(account)
        return {'number': label.number, 'to': label.data['to'], 'grams': label.data['grams']}
