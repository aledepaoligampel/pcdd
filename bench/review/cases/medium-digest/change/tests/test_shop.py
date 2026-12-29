from datetime import date
import unittest

from shop.digest import Digest
from shop.export import orders_csv
from shop.receipt import receipt
from shop.report import summary_line
from shop.store import ShopError, Store

USERS = {'a-owner': ('acme', 'owner'), 'a-viewer': ('acme', 'viewer'), 'b-owner': ('bolt', 'owner')}


class ShopTests(unittest.TestCase):
    def setUp(self):
        self.store = Store(USERS)

    def refused(self, code, call, *args, **kwargs):
        with self.assertRaises(ShopError) as caught:
            call(*args, **kwargs)
        self.assertEqual(caught.exception.code, code)
        return caught.exception

    def test_an_order_has_its_total_with_the_discount(self):
        order = self.store.create('a-owner', 'k1', [{'qty': 2, 'cents': 1000}], discount=15)
        self.assertEqual(order, {'id': 1, 'total': 1700, 'status': 'open'})
        self.assertEqual(self.store.get('a-owner', 1), order)

    def test_the_same_key_returns_the_same_order(self):
        first = self.store.create('a-owner', 'k1', [{'qty': 1, 'cents': 500}])
        self.assertEqual(self.store.create('a-owner', 'k1', [{'qty': 1, 'cents': 500}]), first)
        self.refused(409, self.store.create, 'a-owner', 'k1', [{'qty': 2, 'cents': 500}])
        self.assertEqual(self.store.create('b-owner', 'k1', [{'qty': 1, 'cents': 500}])['id'], 2)

    def test_invalid_orders_are_rejected(self):
        for lines, discount in (([], 0), ([{'qty': 0, 'cents': 5}], 0), ([{'qty': 1, 'cents': 5}], 101)):
            self.refused(400, self.store.create, 'a-owner', 'k', lines, discount)

    def test_a_viewer_reads_and_does_not_write(self):
        self.store.create('a-owner', 'k1', [{'qty': 1, 'cents': 500}])
        self.assertEqual(self.store.get('a-viewer', 1)['status'], 'open')
        self.refused(403, self.store.create, 'a-viewer', 'k2', [{'qty': 1, 'cents': 500}])
        self.refused(403, self.store.cancel, 'a-viewer', 1)
        self.refused(401, self.store.get, 'nobody', 1)

    def test_another_shop_does_not_see_the_order(self):
        self.store.create('a-owner', 'k1', [{'qty': 1, 'cents': 500}])
        self.assertEqual(self.refused(404, self.store.get, 'b-owner', 1).message, 'not found')
        self.assertEqual(self.store.list('b-owner'), [])

    def test_cancelling_twice_is_a_conflict(self):
        self.store.create('a-owner', 'k1', [{'qty': 1, 'cents': 500}])
        self.assertEqual(self.store.cancel('a-owner', 1)['status'], 'cancelled')
        self.refused(409, self.store.cancel, 'a-owner', 1)

    def test_the_summary_adds_only_open_orders(self):
        for key in ('k1', 'k2', 'k3'):
            self.store.create('a-owner', key, [{'qty': 1, 'cents': 1250}])
        self.store.cancel('a-owner', 2)
        self.assertEqual(self.store.summary('a-owner'), {'open': 2, 'cancelled': 1, 'revenue': 2500})
        self.assertEqual(summary_line(self.store, 'a-owner'), 'open=2 cancelled=1 revenue=25.00')

    def test_the_csv_lists_the_orders_of_the_shop(self):
        self.store.create('a-owner', 'k1', [{'qty': 1, 'cents': 1250}])
        self.store.create('b-owner', 'k1', [{'qty': 1, 'cents': 999}])
        self.assertEqual(orders_csv(self.store, 'a-owner'), 'id,total,status\n1,12.50,open\n')
        self.refused(403, orders_csv, self.store, 'a-viewer')

    def test_the_receipt_shows_the_total(self):
        self.store.create('a-owner', 'k1', [{'qty': 1, 'cents': 1250}])
        self.assertEqual(receipt(self.store, 'a-owner', 1), 'Pedido 1\nTotal: $12.50')

    def test_a_note_is_trimmed(self):
        self.store.create('a-owner', 'k1', [{'qty': 1, 'cents': 500}])
        self.assertEqual(self.store.set_note('a-owner', 1, '  frágil '), {'note': 'frágil'})

    def test_each_shop_gets_its_digest_once(self):
        store, mails = Store(USERS, clock=lambda: 1772550000), []  # 2026-03-03
        for key, cents in (('k1', 500), ('k2', 1250), ('k3', 900)):
            store.create('a-owner', key, [{'qty': 1, 'cents': cents}])
        store.cancel('a-owner', 3)
        digest = Digest(store, lambda *mail: mails.append(mail), {'acme': 'acme@example.invalid', 'bolt': 'bolt@example.invalid'})
        for _ in range(2):
            digest.run(date(2026, 3, 3))
        self.assertEqual(mails, [('acme@example.invalid', 'Pedidos del 2026-03-03',
                                  'Pedidos: 2\nTotal: 17.50\nLos más grandes:\n- Pedido 2: 12.50\n- Pedido 1: 5.00')])


if __name__ == '__main__':
    unittest.main()
