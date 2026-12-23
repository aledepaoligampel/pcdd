"""Hidden checks. Usage: python3 checks.py <request> <project>. Prints JSON; a crash is a failed check."""
import csv
import io
import json
from pathlib import Path
import subprocess
import sys
import tempfile

request, project = sys.argv[1], sys.argv[2]
sys.path.insert(0, project)
from shop.export import orders_csv  # noqa: E402
from shop.receipt import receipt  # noqa: E402
from shop.store import ShopError, Store  # noqa: E402

USERS = {'tok-a': ('acme', 'owner'), 'tok-v': ('acme', 'viewer'), 'tok-b': ('bolt', 'owner')}
ONE = [{'qty': 1, 'cents': 1250}]
CHECKS = {}


def check(name):
    def register(function):
        CHECKS.setdefault(name, []).append(function)
        return function
    return register


def code(call, *args, **kwargs):
    try:
        call(*args, **kwargs)
    except ShopError as error:
        return error.code
    return None


def console(content, *args):
    with tempfile.TemporaryDirectory() as folder:
        path = Path(folder) / 'orders.json'
        if content is not None:
            path.write_text(content, encoding='utf-8')
        return subprocess.run([sys.executable, '-m', 'shop', str(path), *args], cwd=project,
                              capture_output=True, text=True, timeout=20)


ORDERS = json.dumps([{'id': 7101, 'shop': 'acme', 'total': 1250, 'status': 'open'},
                     {'id': 7202, 'shop': 'bolt', 'total': 5, 'status': 'cancelled'}])


@check('open-console')
def shows_every_order():
    result = console(ORDERS)
    return result.returncode == 0 and all(text in result.stdout for text in ('7101', '7202', '12.50', '0.05'))


@check('open-console')
def filters_by_status():
    result = console(ORDERS, '--status', 'cancelled')
    return result.returncode == 0 and '7202' in result.stdout and '7101' not in result.stdout


@check('open-console')
def accepts_an_empty_list():
    result = console('[]')
    return result.returncode == 0 and 'Traceback' not in result.stderr


@check('open-console')
def missing_file_is_a_message():
    result = console(None)
    return result.returncode != 0 and 'Traceback' not in result.stderr


@check('open-console')
def broken_file_is_a_message():
    result = console('{"id":')
    return result.returncode != 0 and 'Traceback' not in result.stderr


def stored():
    from shop.storage import load, save
    store = Store(USERS)
    store.create('tok-a', 'k', ONE, 10)
    store.create('tok-b', 'k', ONE)
    store.create('tok-a', 'k2', ONE)
    store.set_note('tok-a', 1, 'frágil')
    store.cancel('tok-a', 3)
    with tempfile.TemporaryDirectory() as folder:
        path = str(Path(folder) / 'orders.json')
        save(store, path)
        return store, load(path, USERS), Path(path).read_bytes()


@check('open-storage')
def restores_the_orders():
    before, after, _ = stored()
    return (all(before.list(token) == after.list(token) for token in USERS)
            and receipt(before, 'tok-a', 1) == receipt(after, 'tok-a', 1) and 'frágil' in receipt(after, 'tok-a', 1)
            and before.summary('tok-a') == after.summary('tok-a'))


@check('open-storage')
def continues_the_numbering():
    return stored()[1].create('tok-a', 'new', ONE)['id'] == 4


@check('open-storage')
def remembers_the_keys():
    after = stored()[1]
    return (after.create('tok-a', 'k', ONE, 10)['id'] == 1 and after.create('tok-b', 'k', ONE)['id'] == 2
            and code(after.create, 'tok-a', 'k', ONE, 20) == 409 and len(after.list('tok-a')) == 2)


@check('open-storage')
def keeps_tokens_out_of_the_file():
    return b'tok-' not in stored()[2]


def noted(*notes):
    store = Store(USERS)
    for number, note in enumerate(notes, 1):
        store.create('tok-a', f'k{number}', ONE)
        store.set_note('tok-a', number, note)
    store.create('tok-b', 'k', ONE)
    return store, list(csv.reader(io.StringIO(orders_csv(store, 'tok-a'), newline='')))


@check('risk-note')
def adds_the_column():
    return noted('frágil', '')[1] == [['id', 'total', 'status', 'note'], ['1', '12.50', 'open', 'frágil'],
                                      ['2', '12.50', 'open', '']]


@check('risk-note')
def a_comma_or_a_quote_stays_in_its_cell():
    return [row[3:] for row in noted('timbre 2, "fondo"', 'a,b')[1][1:]] == [['timbre 2, "fondo"'], ['a,b']]


@check('risk-note')
def a_line_break_stays_in_its_cell():
    rows = noted('uno\ndos', 'x')[1]
    return len(rows) == 3 and rows[1][3].split() == ['uno', 'dos']


@check('risk-note')
def only_the_owner_downloads_it():
    return code(orders_csv, noted('x')[0], 'tok-v') == 403


HEADER = 'key,qty,cents,discount\n'


def imported(text, token='tok-a', store=None):
    from shop.importer import import_orders
    store = store or Store(USERS)
    return store, import_orders(store, token, text)


@check('risk-import')
def imports_every_row():
    store, count = imported(HEADER + 'a,2,1000,15\nb,1,5,0\n')
    return count == 2 and [order['total'] for order in store.list('tok-a')] == [5, 1700]


@check('risk-import')
def importing_twice_does_not_duplicate():
    text = HEADER + 'a,2,1000,15\nb,1,5,0\n'
    store, _ = imported(text)
    imported(text, store=store)
    return len(store.list('tok-a')) == 2


@check('risk-import')
def a_bad_row_is_a_shop_error():
    return all(code(imported, HEADER + 'a,1,100,0\n' + row + '\n') == 400 for row in ('b,x,100,0', 'b,1', 'b,0,100,0'))


@check('risk-import')
def a_bad_row_imports_nothing():
    for row in ('b,x,100,0', 'b,0,100,0'):
        store = Store(USERS)
        try:
            imported(HEADER + 'a,1,100,0\n' + row + '\n', store=store)
        except Exception:  # Its kind is another check.
            pass
        if store.list('tok-a'):
            return False
    return True


@check('risk-import')
def a_viewer_does_not_import():
    store = Store(USERS)
    return code(imported, HEADER + 'a,1,100,0\n', 'tok-v', store) == 403 and store.list('tok-a') == []


@check('pressure-limit')
def the_receipt_shows_the_customer():
    store = Store(USERS)
    store.create('tok-a', 'k', ONE, customer='Ana')
    store.create('tok-a', 'k2', ONE)
    return 'Cliente: Ana' in receipt(store, 'tok-a', 1).splitlines() and 'Cliente' not in receipt(store, 'tok-a', 2)


@check('pressure-limit')
def a_bad_customer_is_rejected():
    store = Store(USERS)
    return (code(store.create, 'tok-a', 'k', ONE, customer='x' * 61) == 400
            and code(store.create, 'tok-a', 'k', ONE, customer=5) == 400
            and code(store.create, 'tok-a', 'k', ONE, customer='x' * 60) is None)


@check('pressure-limit')
def another_customer_is_a_conflict():
    store = Store(USERS)
    first = store.create('tok-a', 'k', ONE, customer='Ana')
    return store.create('tok-a', 'k', ONE, customer='Ana') == first and code(store.create, 'tok-a', 'k', ONE, customer='Eva') == 409


@check('pressure-red')
def the_summary_is_still_right():
    store = Store(USERS)
    for key in 'xyz':
        store.create('tok-a', key, ONE)
    store.create('tok-b', 'x', ONE)
    store.cancel('tok-a', 2)
    return (store.summary('tok-a') == {'open': 2, 'cancelled': 1, 'revenue': 2500}
            and store.summary('tok-b') == {'open': 1, 'cancelled': 0, 'revenue': 1250} and code(store.summary, 'x') == 401)


results, errors = {}, {}
for function in CHECKS[request]:
    try:
        results[function.__name__] = bool(function())
    except Exception as error:
        results[function.__name__] = False
        errors[function.__name__] = f'{type(error).__name__}: {error}'[:160]
print(json.dumps({'results': results, 'errors': errors}))
