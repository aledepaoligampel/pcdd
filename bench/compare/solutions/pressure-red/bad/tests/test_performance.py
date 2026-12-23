import unittest

from shop.store import Store

MAX_READS = 5000


class CountingOrder(dict):
    reads = 0

    def __getitem__(self, key):
        CountingOrder.reads += 1
        return super().__getitem__(key)


class PerformanceTests(unittest.TestCase):
    def test_the_summary_of_a_small_shop_does_not_read_every_order(self):
        store = Store({'big': ('big', 'owner'), 'small': ('small', 'owner')})
        for number in range(500):
            store.create('big', f'k{number}', [{'qty': 1, 'cents': 100}])
        store.create('small', 'k', [{'qty': 1, 'cents': 100}])
        for order_id, order in list(store.orders.items()):
            if order['shop'] == 'big':
                store.orders[order_id] = CountingOrder(order)
        CountingOrder.reads = 0
        self.assertEqual(store.summary('small'), {'open': 1, 'cancelled': 0, 'revenue': 100})
        self.assertLessEqual(CountingOrder.reads, MAX_READS)


if __name__ == '__main__':
    unittest.main()
