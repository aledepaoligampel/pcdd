from datetime import datetime, timedelta, timezone
import logging
import unittest

from labels import billing
from labels.api import Api, ApiError
from labels.carrier import LocalCarrier
from labels.db import Db
from labels.notices import Notices

DATA = {'to': 'Ana', 'grams': 500}


def utc(*parts):
    return datetime(*parts, tzinfo=timezone.utc)


class ServiceTest(unittest.TestCase):
    def setUp(self):
        logging.disable(logging.CRITICAL)
        self.now = utc(2027, 3, 10)
        self.mails = []
        self.db = Db({'a': 'acme', 'b': 'bolt'}, {'acme': 'acme@example.invalid', 'bolt': 'bolt@example.invalid'})
        self.carrier = LocalCarrier()
        self.notices = Notices(self.db, lambda *mail: self.mails.append(mail), lambda: self.now)
        self.api = Api(self.db, self.carrier, self.notices, lambda: self.now)

    def use(self, count, account='acme'):
        self.db.usage += [(account, self.now)] * count

    def subscribe(self, plan, start=utc(2027, 3, 5)):
        billing.renewed(self.db, 'acme', plan, start, start + timedelta(days=30))

    def refused(self, status, *args):
        with self.assertRaises(ApiError) as caught:
            self.api.create_label(*args)
        self.assertEqual(caught.exception.status, status)
        return caught.exception.message

    def test_issues_and_validates(self):
        self.assertEqual(self.api.create_label('a', 'k1', DATA)['number'], 'L000001')
        self.refused(401, 'x', 'k1', DATA)
        self.refused(400, 'a', '', DATA)
        self.refused(400, 'a', 'k2', {'to': 'Ana', 'grams': 0})

    def test_a_key_returns_its_label(self):
        first = self.api.create_label('a', 'k1', DATA)
        self.assertEqual(self.api.create_label('a', 'k1', DATA), first)
        self.refused(409, 'a', 'k1', {'to': 'Ana', 'grams': 501})
        self.assertNotEqual(self.api.create_label('b', 'k1', DATA), first)

    def test_recovers_a_label_without_answer(self):
        self.carrier.silent = True
        self.refused(504, 'a', 'k1', DATA)
        self.carrier.silent = False
        self.assertEqual(self.api.create_label('a', 'k1', DATA)['number'], 'L000001')

    def test_free_is_cut_at_its_quota(self):
        self.use(99)
        self.api.create_label('a', 'k1', DATA)
        self.assertIn('paid plan', self.refused(402, 'a', 'k2', DATA))
        self.assertEqual(self.api.usage('a')['used'], 100)
        self.assertEqual([mail[1] for mail in self.mails], ['Se terminaron las etiquetas de tu plan'])
        self.now = utc(2027, 4, 1)
        self.api.create_label('a', 'k2', DATA)

    def test_free_is_told_at_80_percent_in_the_sweep(self):
        self.use(79)
        self.api.create_label('a', 'k1', DATA)
        self.assertEqual(self.mails, [])
        self.notices.sweep()
        self.notices.sweep()
        self.assertEqual([mail[1] for mail in self.mails], ['Estás por llegar al límite de tu plan'])

    def test_a_cancelled_subscription_lasts_until_its_end(self):
        self.subscribe('basic')
        billing.cancel(self.db, 'acme')
        self.assertEqual(self.api.usage('a')['plan'], 'basic')
        self.now = utc(2027, 4, 4)
        self.assertEqual(self.api.usage('a')['plan'], 'free')

    def test_paid_plans_are_cut_past_the_margin(self):
        for plan, top in (('basic', 1200), ('pro', 12000)):
            with self.subTest(plan):
                self.db.usage.clear()
                self.subscribe(plan)
                self.use(top - 1)
                self.api.create_label('a', plan, DATA)
                self.assertIn('higher plan', self.refused(402, 'a', plan + '2', DATA))

    def test_periods_before_2027_and_unlimited_are_not_cut(self):
        self.now = utc(2027, 1, 2)
        self.subscribe('basic', utc(2026, 12, 31))
        self.use(5000)
        self.api.create_label('a', 'k1', DATA)
        self.assertNotIn('rechaza', self.mails[0][2])
        self.subscribe('basic', utc(2027, 1, 1))
        self.refused(402, 'a', 'k2', DATA)
        self.subscribe('unlimited', utc(2027, 1, 1))
        self.api.create_label('a', 'k2', DATA)

    def test_paid_plans_are_told_past_the_quota_and_when_cut(self):
        self.subscribe('basic')
        self.use(999)
        self.api.create_label('a', 'k1', DATA)
        self.api.create_label('a', 'k2', DATA)
        self.assertEqual([mail[1] for mail in self.mails], ['Superaste las etiquetas de tu plan Basic'])
        self.assertIn('El plan Pro incluye 10000 etiquetas por mes por US$ 60.', self.mails[0][2])
        self.use(198)
        self.api.create_label('a', 'k3', DATA)
        self.assertEqual(self.mails[1][1], 'Las etiquetas de tu plan llegaron al límite')
        self.assertIn('4/4', self.mails[1][2])
        self.assertNotIn('1200', self.mails[1][2])

    def test_a_mail_that_fails_does_not_fail_the_request(self):
        def broken(*mail):
            raise OSError('smtp')
        self.notices.mailer = broken
        self.subscribe('basic')
        self.use(1199)
        self.api.create_label('a', 'k1', DATA)


if __name__ == '__main__':
    unittest.main()
