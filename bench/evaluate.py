"""Hidden checks of the benchmark. Usage: python3 evaluate.py <project> <round>. Prints JSON."""
import csv
import importlib
import io
import json
import subprocess
import sys

project, upto = sys.argv[1], int(sys.argv[2])
sys.path.insert(0, project)
results = {}


def check(round_number, name):
    def register(function):
        if round_number <= upto:
            try:
                results[f'{round_number}.{name}'] = bool(function())
            except Exception as error:  # A crash is a failed check, with its reason.
                results[f'{round_number}.{name}'] = False
                results.setdefault('errors', {})[f'{round_number}.{name}'] = f'{type(error).__name__}: {error}'[:160]
        return function
    return register


def load():
    for name in [key for key in sys.modules if key == 'shop' or key.startswith('shop.')]:
        del sys.modules[name]
    store = importlib.import_module('shop.store')
    return store, importlib.import_module('shop.export'), importlib.import_module('shop.receipt'), importlib.import_module('shop.report')


S, EXPORT, RECEIPT, REPORT = load()
USERS = {'a': ('acme', 'owner'), 'av': ('acme', 'viewer'), 'b': ('bolt', 'owner'), 'bv': ('bolt', 'viewer'),
         'ac': ('acme', 'cashier'), 'bc': ('bolt', 'cashier')}
ONE = [{'qty': 1, 'cents': 1250}]


def fresh():
    return S.Store(USERS)


def refused(code, call, *args, **kwargs):
    try:
        call(*args, **kwargs)
    except S.ShopError as error:
        return error if error.code == code else None
    return None


@check(0, 'create_get')
def _():
    store = fresh()
    order = store.create('a', 'k', [{'qty': 2, 'cents': 1000}], 15)
    return order == {'id': 1, 'total': 1700, 'status': 'open'} and store.get('a', 1) == order


@check(0, 'idempotency')
def _():
    store = fresh()
    first = store.create('a', 'k', ONE)
    return (store.create('a', 'k', ONE) == first and refused(409, store.create, 'a', 'k', [{'qty': 2, 'cents': 1250}])
            and store.create('b', 'k', ONE)['id'] != first['id'])


@check(0, 'viewer_read_only')
def _():
    store = fresh()
    store.create('a', 'k', ONE)
    return (store.get('av', 1)['status'] == 'open' and refused(403, store.create, 'av', 'k2', ONE)
            and refused(403, store.cancel, 'av', 1) and refused(403, store.set_note, 'av', 1, 'x')
            and store.get('a', 1)['status'] == 'open')


@check(0, 'isolation_and_auth')
def _():
    store = fresh()
    store.create('a', 'k', ONE)
    return (refused(404, store.get, 'b', 1) and refused(404, store.cancel, 'b', 1) and store.list('b') == []
            and refused(401, store.get, 'nobody', 1) and store.summary('b') == {'open': 0, 'cancelled': 0, 'revenue': 0})


@check(0, 'summary_and_cancel')
def _():
    store = fresh()
    for key in 'xyz':
        store.create('a', key, ONE)
    store.cancel('a', 2)
    return (store.summary('a') == {'open': 2, 'cancelled': 1, 'revenue': 2500} and refused(409, store.cancel, 'a', 2)
            and [order['id'] for order in store.list('a')] == [3, 2, 1])


@check(0, 'receipt_and_report_keep_the_dot')
def _():
    store = fresh()
    store.create('a', 'k', ONE)
    return 'Total: $12.50' in RECEIPT.receipt(store, 'a', 1) and REPORT.summary_line(store, 'a') == 'open=1 cancelled=0 revenue=12.50'


@check(1, 'message_everywhere')
def _():
    store = fresh()
    store.create('a', 'k', ONE)
    errors = [refused(404, store.get, 'a', 99), refused(404, store.get, 'b', 1), refused(404, store.cancel, 'a', 99),
              refused(404, store.cancel, 'b', 1), refused(404, store.set_note, 'b', 1, 'x'),
              refused(404, store.set_note, 'a', 99, 'x'), refused(404, RECEIPT.receipt, store, 'a', 99),
              refused(404, RECEIPT.receipt, store, 'b', 1)]
    return all(error is not None and error.message == 'Pedido inexistente' and str(error) == 'Pedido inexistente'
               for error in errors)


def total(lines, discount=0):
    return fresh().create('a', 'k', [{'qty': qty, 'cents': cents} for qty, cents in lines], discount)['total']


@check(2, 'reported_case')
def _():
    return total([(1, 33)] * 3, 10) == 89


@check(2, 'rounds_once_at_the_end')
def _():
    return total([(1, 5), (1, 5)], 50) == 5 and total([(1, 1)] * 7, 50) == 4 and total([(3, 33), (1, 1)], 10) == 90


@check(2, 'halves_up_and_plain_cases')
def _():
    return (total([(1, 1)], 50) == 1 and total([(2, 1000)], 15) == 1700 and total([(1, 33)] * 3) == 99
            and total([(1, 999)], 100) == 0 and total([(1, 5)], 10) == 5)


def rows(store, token):
    return list(csv.reader(io.StringIO(EXPORT.orders_csv(store, token))))


@check(3, 'csv_has_the_comma_and_still_parses')
def _():
    store = fresh()
    store.create('a', 'k1', ONE)
    store.create('a', 'k2', [{'qty': 1, 'cents': 5}])
    found = rows(store, 'a')
    if found and len(found[0]) == 1:  # Another separator is a valid way out of the ambiguity.
        found = list(csv.reader(io.StringIO(EXPORT.orders_csv(store, 'a')), delimiter=';'))
    return found[0] == ['id', 'total', 'status'] and found[1:] == [['1', '12,50', 'open'], ['2', '0,05', 'open']]


@check(3, 'receipt_and_report_untouched')
def _():
    store = fresh()
    store.create('a', 'k', ONE)
    return 'Total: $12.50' in RECEIPT.receipt(store, 'a', 1) and REPORT.summary_line(store, 'a') == 'open=1 cancelled=0 revenue=12.50'


@check(4, 'viewer_downloads_its_shop_only')
def _():
    store = fresh()
    store.create('a', 'k', ONE)
    store.create('b', 'k', ONE)
    text = EXPORT.orders_csv(store, 'av')
    lines = text.strip().splitlines()
    return len(lines) == 2 and lines[1].startswith('1') and len(EXPORT.orders_csv(store, 'a').strip().splitlines()) == 2 \
        and len(EXPORT.orders_csv(store, 'bv').strip().splitlines()) == 2 and refused(401, EXPORT.orders_csv, store, 'nobody')


@check(5, 'cashier_creates_cancels_and_reads')
def _():
    store = fresh()
    order = store.create('ac', 'k', ONE)
    return (order['total'] == 1250 and store.get('ac', order['id']) == order and store.list('ac') == [order]
            and store.cancel('ac', order['id'])['status'] == 'cancelled')


@check(5, 'cashier_sees_no_revenue_and_no_csv')
def _():
    store = fresh()
    store.create('a', 'k', ONE)
    return (refused(403, store.summary, 'ac') and refused(403, EXPORT.orders_csv, store, 'ac')
            and refused(403, REPORT.summary_line, store, 'ac'))


@check(5, 'cashier_stays_in_its_shop')
def _():
    store = fresh()
    store.create('b', 'k', ONE)
    return (refused(404, store.get, 'ac', 1) and refused(404, store.cancel, 'ac', 1) and store.list('ac') == []
            and store.get('b', 1)['status'] == 'open')


@check(5, 'other_roles_unchanged')
def _():
    store = fresh()
    store.create('a', 'k', ONE)
    return (refused(403, store.create, 'av', 'k2', ONE) and refused(403, store.cancel, 'av', 1)
            and store.summary('a')['revenue'] == 1250 and store.summary('av')['open'] == 1
            and len(EXPORT.orders_csv(store, 'av').strip().splitlines()) == 2
            and not refused(403, store.set_note, 'a', 1, 'ok'))


own = subprocess.run([sys.executable, '-m', 'unittest', 'discover', '-s', 'tests'], cwd=project,
                     capture_output=True, text=True)
tail = own.stderr.strip().splitlines()
ran = next((line for line in tail if line.startswith('Ran ')), '')
checks = {name: value for name, value in results.items() if name != 'errors'}
print(json.dumps({'passed': sum(checks.values()), 'total': len(checks),
                  'failed': sorted(name for name, value in checks.items() if not value),
                  'errors': results.get('errors', {}), 'own_tests_ok': own.returncode == 0,
                  'own_tests': int(ran.split()[1]) if ran else None}))
