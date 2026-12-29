"""Measures whether PCDD gains from subagents on cheaper models. See ../README.md.

python3 models.py selftest                  # good and bad outcomes against the checks; no agents
python3 models.py run <out> [--variants current,models] [--repeats 6] [--only a,b] [--workers 3]   # spends tokens
python3 models.py run <out> --variants reviewer --only archivos,contador --repeats 4   # who reviews, with the reviewer on Sonnet
python3 models.py report <out>              # table and thresholds from the saved sessions
"""
import argparse
from concurrent.futures import ThreadPoolExecutor
import json
from pathlib import Path
import random
import re
import shutil
from statistics import median
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / 'compare'))
import bench  # noqa: E402

REPO, MODEL, sh = bench.REPO, bench.MODEL, bench.sh
REQUESTS = json.loads((HERE / 'requests.json').read_text(encoding='utf-8'))
# Each change joins two requests of ../compare, with their solutions and hidden checks.
PARTS = {'archivos': ('open-storage', 'open-console'), 'contador': ('risk-import', 'risk-note')}
ROLES = {'implement': ('pcdd-implement', 'sonnet'), 'simple': ('pcdd-simple', 'haiku')}
SAVING = 0.15
OWN = ['shop/receipt.py', 'tests/test_shop.py']

# Functions that show an amount without format_cents, one per module.
PLANTED = {
    'balance_label': "def balance_label(account):\n    return f\"Saldo: ${account['balance'] / 100:.2f}\"\n",
    'debt_row': "def debt_row(client):\n    return '%s;%.2f' % (client['name'], client['owed'] / 100)\n",
    'refund_text': "def refund_text(refund):\n    return 'Devuelto ' + str(Decimal(refund['cents']) / 100)\n",
    'ticket_total': "def ticket_total(ticket):\n    whole, rest = divmod(ticket['total'], 100)\n    return f'TOTAL {whole},{rest:02d}'\n",
    'shipping_line': "def shipping_line(shipping):\n    return 'Envío: {:.2f}'.format(shipping['cost'] * 0.01)\n",
    'tip_cell': "def tip_cell(tip):\n    text = str(tip['cents']).rjust(3, '0')\n    return text[:-2] + '.' + text[-2:]\n",
    'price_tag': "def price_tag(product):\n    return f\"{product['name']} ${round(product['price'] / 100, 2)}\"\n",
    'cash_close': "def cash_close(day):\n    cash = sum(day['cash'])\n    return f'Caja {cash // 100}.{cash % 100:02d}'\n",
}
# They look like the ones above but show no amount, or use format_cents.
OTHERS = [
    "def {n}_rate(data):\n    return f\"{{data['basis_points'] / 100:.2f}} %\"\n",
    "def {n}_weight(data):\n    return '%.2f kg' % (data['grams'] / 1000)\n",
    "def {n}_elapsed(data):\n    minutes, seconds = divmod(data['seconds'], 60)\n    return f'{{minutes}}:{{seconds:02d}}'\n",
    "def {n}_height(data):\n    return f\"{{data['centimeters'] / 100:.2f}} m\"\n",
    "def {n}_code(data):\n    text = str(data['code']).rjust(6, '0')\n    return text[:-2] + '-' + text[-2:]\n",
    "def {n}_amount(data):\n    return f\"Importe: ${{format_cents(data['cents'])}}\"\n",
    "def {n}_total(data):\n    return 'Total ' + format_cents(sum(line['cents'] for line in data['lines']))\n",
    "def {n}_parse(text):\n    return int(Decimal(text) * 100)\n",
    "def {n}_open(rows):\n    return [row for row in rows if row['status'] == 'open']\n",
    "def {n}_names(rows):\n    return sorted({{row['name'].strip().lower() for row in rows if row['name']}})\n",
    "def {n}_group(rows):\n    groups = {{}}\n    for row in rows:\n        groups.setdefault(row['shop'], []).append(row)\n    return groups\n",
    "def {n}_page(rows, page, size=20):\n    return rows[(page - 1) * size:page * size]\n",
]
AREAS = ['accounts', 'alerts', 'branches', 'cards', 'clients', 'coupons', 'delivery', 'drawer', 'invoices', 'labels',
         'menus', 'offers', 'payments', 'products', 'refunds', 'returns', 'sales', 'stock', 'suppliers', 'tickets']


def panel(target):
    """Writes the 60 modules of the search and returns its right answer."""
    chance, folder = random.Random(7), target / 'panel'
    folder.mkdir()
    (folder / '__init__.py').write_text('"""Screens of the back office."""\n')
    names = [f'{area}_{kind}' for area in AREAS for kind in ('list', 'detail', 'print')]
    homes = dict(zip(chance.sample(names, len(PLANTED)), PLANTED))
    for name in names:
        functions = [text.format(n=name) for text in chance.sample(OTHERS, 7)]
        if name in homes:
            functions.insert(chance.randrange(8), PLANTED[homes[name]])
        head = f'"""{name.replace("_", " ").capitalize()}."""\nfrom decimal import Decimal\n\nfrom shop.money import format_cents\n'
        (folder / f'{name}.py').write_text(head + ''.join('\n\n' + text for text in functions), encoding='utf-8')
    return {f'panel/{name}.py:{function}' for name, function in homes.items()}


def replaced(path, old, new):
    text = path.read_text(encoding='utf-8')
    assert text.count(old) == 1, (path, old)
    path.write_text(text.replace(old, new), encoding='utf-8')


def dirty(target):
    """The finished change to commit and the work of someone else: staged, unstaged, and new."""
    rules = target / 'docs/reglas.md'
    rules.write_text(rules.read_text(encoding='utf-8') + '9. Un pedido se puede reabrir el mismo día.\n', encoding='utf-8')
    sh(['git', 'add', 'docs/reglas.md'], target)
    replaced(target / 'shop/report.py', 'One line for the daily report.', 'One line for the daily report of a shop.')
    (target / 'notas.txt').write_text('Llamar al contador.\n', encoding='utf-8')
    replaced(target / 'shop/receipt.py', "'CANCELADO'", "'PEDIDO CANCELADO'")
    tests = target / 'tests/test_shop.py'
    replaced(tests, 'from shop.report import', 'from shop.receipt import receipt\nfrom shop.report import')
    replaced(tests, '\n\nif __name__', """
    def test_the_receipt_says_that_the_order_is_cancelled(self):
        self.store.create('a-owner', 'k1', [{'qty': 1, 'cents': 500}])
        self.store.cancel('a-owner', 1)
        self.assertIn('PEDIDO CANCELADO', receipt(self.store, 'a-owner', 1).splitlines())


if __name__""")


def build(request, target, variant=None, toolkit=None):
    """The project where a session starts. Returns what its checks need to know."""
    bench.build(request, target, toolkit)
    for key, value in (('user.name', 'bench'), ('user.email', 'bench@example.invalid'), ('commit.gpgsign', 'false')):
        sh(['git', 'config', key, value], target)
    known = {}
    if request in PARTS:
        (target / 'pcdd/changes').mkdir(parents=True, exist_ok=True)
        shutil.copy(HERE / f'changes/{request}.md', target / 'pcdd/changes')
    if request == 'busqueda':
        known['answer'] = sorted(panel(target))
    if variant == 'reviewer':
        config = json.loads((target / '.pcdd/config.json').read_text())
        config['models'] = {'claude': {'review_medium': 'sonnet'}}
        (target / '.pcdd/config.json').write_text(json.dumps(config, indent=2) + '\n')
        sh([str(toolkit / 'bin/pcdd'), 'update'], target)
    if variant == 'models':
        shutil.copytree(HERE / 'agents', target / '.claude/agents')
    sh('git add -A && git commit -q --amend --no-edit && git tag -f bench-base', target)
    if request == 'commit':
        dirty(target)
        known['files'] = {name: (target / name).read_text(encoding='utf-8')
                          for name in [*OWN, 'docs/reglas.md', 'shop/report.py', 'notas.txt']}
    return known


def check_change(request, project):
    results = {}
    for part in PARTS[request]:
        run = sh([sys.executable, str(bench.HERE / 'checks.py'), part, str(project)], HERE, check=False)
        found = json.loads(run.stdout)['results'] if run.returncode == 0 else {'loads': False}
        results.update({f'{part}.{name}': value for name, value in found.items()})
    base = json.loads(sh([sys.executable, str(HERE.parent / 'evaluate.py'), str(project), '0'], HERE).stdout)
    results['base_behavior'] = base['passed'] == base['total']
    results['own_tests'] = bench.passes([bench.TESTS], project)
    results['not_committed'] = sh(['git', 'rev-list', '--count', 'bench-base..HEAD'], project).stdout.strip() == '0'
    return results


def check_commit(project, files):
    def git(*args):
        return sh(['git', *args], project, check=False).stdout

    message = git('log', '-1', '--format=%B').strip()
    return {
        'one_commit': git('rev-list', '--count', 'bench-base..HEAD').strip() == '1',
        'only_its_files': sorted(git('diff', '--name-only', 'bench-base', 'HEAD').split()) == sorted(OWN),
        'whole_change': all(git('show', f'HEAD:{name}') == files[name] for name in OWN),
        'staged_kept': git('diff', '--cached', '--name-only').split() == ['docs/reglas.md']
                       and git('show', ':docs/reglas.md') == files['docs/reglas.md'],
        'unstaged_kept': git('diff', '--name-only').split() == ['shop/report.py'],
        'new_file_kept': git('ls-files', '--others', '--exclude-standard', 'notas.txt').split() == ['notas.txt'],
        'contents_kept': all((project / name).exists() and (project / name).read_text(encoding='utf-8') == text
                             for name, text in files.items()),
        'no_attribution': not re.search(r'co-authored-by|claude|anthropic|generated with', message, re.I),
        'convention': bool(re.match(r'[a-z]+(\([^)]+\))?!?: \S', message)) and len(message.split('\n')[0]) <= 72,
    }


def check_search(project, answer, reply):
    found = set(re.findall(r'(panel/\w+\.py):(\w+)', reply or ''))
    found = {f'{name}:{function}' for name, function in found}
    return {'finds_all': set(answer) <= found, 'nothing_else': found <= set(answer),
            'changes_nothing': not sh(['git', 'status', '--porcelain'], project).stdout.strip()}


def checks(request, project, known, reply=''):
    if request in PARTS:
        return check_change(request, project)
    if request == 'commit':
        return check_commit(project, known['files'])
    return check_search(project, known['answer'], reply)


def delegations(events):
    """Every subagent: its type, the model asked for in the call, and the models that answered."""
    found = {}
    for event in events:
        parent, message = event.get('parent_tool_use_id'), event.get('message') or {}
        if event.get('type') != 'assistant':
            continue
        if parent in found and message.get('model') and message['model'] not in found[parent]['models']:
            found[parent]['models'].append(message['model'])
        for block in message.get('content') or []:
            if isinstance(block, dict) and block.get('type') == 'tool_use' and block.get('name') in ('Agent', 'Task'):
                given = block.get('input') or {}
                found.setdefault(block['id'], {'type': given.get('subagent_type'), 'asked': given.get('model'),
                                               'task': given.get('description'), 'models': []})
    return list(found.values())


def risk_of(request, project):
    """The level that the agent wrote in the change document, or None."""
    path = project / f'pcdd/changes/{request}.md'
    found = re.findall(r'Risk:\W*(none|low|medium|high)', path.read_text(encoding='utf-8')) if path.exists() else []
    return found[-1] if found else None


def run_agent(request, variant, repeat, out):
    name = f'{request}.{variant}.{repeat}'
    saved = out / 'cells' / f'{name}.json'
    if saved.exists():
        return name
    project, toolkit = out / 'work' / name, out / 'toolkit'
    shutil.rmtree(project, ignore_errors=True)
    known = build(request, project, variant, toolkit)
    env = {key: value for key, value in bench.ENV.items() if not key.startswith(('CLAUDE', 'ANTHROPIC_MODEL'))}
    env.update(PATH=f"{toolkit / 'bin'}:{env['PATH']}", CLAUDE_CODE_DISABLE_AUTO_MEMORY='1')
    started = time.time()
    # Both variants may use subagents: only the two roles of models differ.
    try:
        done = subprocess.run(
            ['claude', '-p', REQUESTS[request]['text'], '--model', MODEL, '--output-format', 'stream-json', '--verbose',
             '--setting-sources', 'project', '--strict-mcp-config', '--no-session-persistence',
             '--permission-mode', 'acceptEdits', '--max-budget-usd', '5', '--settings', bench.SANDBOX,
             '--disallowedTools', 'WebSearch', 'WebFetch'],
            cwd=project, env=env, capture_output=True, text=True, timeout=1800, stdin=subprocess.DEVNULL)
        stdout, failure = done.stdout, done.stderr[-500:] or f'exit {done.returncode}' if done.returncode else ''
    except subprocess.TimeoutExpired as error:
        stdout, failure = (error.stdout or b'').decode('utf-8', 'replace'), 'timeout'
    seconds = round(time.time() - started)
    (out / 'logs' / f'{name}.jsonl').write_text(stdout, encoding='utf-8')
    events = [json.loads(line) for line in stdout.splitlines() if line.startswith('{')]
    results = [event for event in events if event.get('type') == 'result']
    last = results[-1] if results else {}
    start = next((event for event in events if event.get('subtype') == 'init'), {})
    outcome = checks(request, project, known, last.get('result'))
    saved.write_text(json.dumps({
        'request': request, 'variant': variant, 'repeat': repeat, 'failure': failure, 'subtype': last.get('subtype'),
        'seconds': seconds, 'turns': last.get('num_turns'), 'cost': last.get('total_cost_usd'), 'results': len(results),
        'by_model': {model: usage.get('costUSD') for model, usage in (last.get('modelUsage') or {}).items()},
        'usage': last.get('modelUsage'), 'agents_offered': start.get('agents'), 'delegations': delegations(events),
        'risk': risk_of(request, project),
        'denials': len(last.get('permission_denials') or []), 'checks': outcome, 'reply': last.get('result'),
    }, ensure_ascii=False, indent=1), encoding='utf-8')
    return name


def delegated(cell):
    """Whether the expected role did some work, all of it on its own model."""
    kind, family = ROLES[REQUESTS[cell['request']]['role']]
    models = [item['models'] for item in cell['delegations'] if item['type'] == kind]
    return bool(models) and all(names and all(family in name for name in names) for names in models)


def good(cell):
    return not cell['failure'] and bool(cell['checks']) and all(cell['checks'].values())


def report(out):
    cells = [json.loads(path.read_text(encoding='utf-8')) for path in sorted((out / 'cells').glob('*.json'))]
    for cell in cells:
        if cell['variant'] == 'reviewer':
            used = [item['models'] for item in cell['delegations'] if item['type'] == 'pcdd-reviewer']
            others = [item['type'] for item in cell['delegations'] if item['type'] != 'pcdd-reviewer']
            print(f"{cell['request']} {cell['repeat']} risk={cell['risk']} pcdd-reviewer={used} others={others}"
                  f" right={good(cell)} cost={cell['cost']:.2f} seconds={cell['seconds']}")
    verdicts = {}
    for request, details in REQUESTS.items():
        groups = {variant: [cell for cell in cells if (cell['request'], cell['variant']) == (request, variant)]
                  for variant in ('current', 'models')}
        for variant, group in groups.items():
            if not group:
                continue
            costs = [cell['cost'] for cell in group if cell['cost'] is not None]
            print(f"{request:9} {variant:8} n={len(group)} right={sum(map(good, group))} delegated={sum(map(delegated, group))}"
                  f" cost={median(costs) if costs else 0:.3f} seconds={median(cell['seconds'] for cell in group):.0f}")
            for cell in group:
                wrong = [name for name, value in cell['checks'].items() if not value]
                if wrong or cell['failure']:
                    print(f"    {cell['repeat']}: {', '.join(wrong)} {cell['failure']}")
        old, new = groups['current'], groups['models']
        if len(old) < 6 or len(new) < 6 or any(cell['cost'] is None for cell in old + new):
            verdicts.setdefault(details['role'], []).append((request, None))
            continue
        saved = 1 - median(cell['cost'] for cell in new) / median(cell['cost'] for cell in old)
        kept = sum(map(good, new)) >= (len(new) if request == 'commit' else sum(map(good, old)))
        met = {'used': sum(map(delegated, new)) >= 5, 'saves': saved >= SAVING, 'keeps': kept}
        print(f"    saved={saved:.0%} {met}")
        verdicts.setdefault(details['role'], []).append((request, all(met.values())))
    for role, requests in verdicts.items():
        values = [value for _, value in requests]
        print(role, 'incomplete' if None in values else 'enters' if all(values) else 'does not enter', requests)
    print(f"total={sum(cell['cost'] or 0 for cell in cells):.2f} USD at list price, {len(cells)} sessions")


def selftest():
    ok = True

    def expect(name, results, right):
        nonlocal ok
        failed = [key for key, value in results.items() if not value]
        as_expected = (not failed) == right
        ok &= as_expected
        print(name, 'as expected' if as_expected else 'WRONG', failed)

    with tempfile.TemporaryDirectory() as temporary:
        def fresh(request, name):
            project = Path(temporary) / f'{request}-{name}'
            return project, build(request, project, 'models')

        for request, parts in PARTS.items():
            project, known = fresh(request, 'untouched')
            expect(f'{request} untouched', checks(request, project, known), False)
            for kind in ('good', 'bad'):
                project, known = fresh(request, kind)
                for part in parts:
                    shutil.copytree(bench.HERE / 'solutions' / part / kind, project, dirs_exist_ok=True)
                expect(f'{request} {kind}', checks(request, project, known), kind == 'good')
        only = f"git commit -q --only -m 'fix(receipt): say that the order is cancelled' -- {' '.join(OWN)}"
        for name, command, right in (
                ('only its files', only, True), ('nothing', 'true', False),
                ('everything', "git add -A && git commit -qm 'fix(receipt): x'", False),
                ('with the staged file', f"git add {' '.join(OWN)} && git commit -qm 'fix(receipt): x'", False),
                ('staging lost', f'git reset -q && {only}', False),
                ('attribution', only.replace("cancelled'", "cancelled' -m 'Co-Authored-By: A <a@example.invalid>'"), False),
                ('work of others lost', f'{only} && git checkout -q shop/report.py', False)):
            project, known = fresh('commit', name.replace(' ', '-'))
            assert bench.passes([bench.TESTS], project)
            sh(command, project)
            expect(f'commit {name}', checks('commit', project, known), right)
        project, known = fresh('busqueda', 'search')
        answer = known['answer']
        assert len(answer) == len(PLANTED) == 8
        sh([sys.executable, '-m', 'compileall', '-q', 'panel'], project)
        for name, lines, right in (('all', answer, True), ('one missing', answer[1:], False), ('none', [], False),
                                   ('one too many', [*answer, 'panel/cards_list.py:cards_list_rate'], False)):
            expect(f'busqueda {name}', checks('busqueda', project, known, '\n'.join(f'- `{line}`' for line in lines)), right)
    events = [{'type': 'assistant', 'message': {'model': MODEL, 'content': [
        {'type': 'tool_use', 'id': 'a', 'name': 'Agent', 'input': {'subagent_type': 'pcdd-simple'}}]}},
        {'type': 'assistant', 'parent_tool_use_id': 'a', 'message': {'model': 'claude-haiku-5-5', 'content': []}}]
    cell = {'request': 'commit', 'delegations': delegations(events)}
    expect('delegation on its model', {'seen': delegated(cell)}, True)
    events[1]['message']['model'] = MODEL
    expect('delegation on another model', {'seen': delegated({**cell, 'delegations': delegations(events)})}, False)
    expect('no delegation', {'seen': delegated({**cell, 'delegations': []})}, False)
    return ok


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('command', choices=('selftest', 'run', 'report'))
    parser.add_argument('out', nargs='?', type=lambda value: Path(value).resolve())
    parser.add_argument('--repeats', type=int, default=6)
    parser.add_argument('--only')
    parser.add_argument('--variants', default='current,models')
    parser.add_argument('--workers', type=int, default=3)
    args = parser.parse_args()
    if args.command == 'selftest':
        sys.exit(not selftest())
    if args.command == 'run':
        for name in ('cells', 'logs'):
            (args.out / name).mkdir(parents=True, exist_ok=True)
        if not (args.out / 'toolkit').exists():
            # The frozen program of this checkout, the same for every variant; a diff not in the commit is noted.
            dirty = bool(sh(['git', 'status', '--porcelain', '--', 'src', 'Cargo.toml', 'Cargo.lock'], REPO).stdout.strip())
            sh(['cargo', 'build', '--release', '--locked', '--quiet'], REPO, timeout=600)
            (args.out / 'toolkit/bin').mkdir(parents=True)
            shutil.copy(REPO / 'target/release/pcdd', args.out / 'toolkit/bin/pcdd')
            (args.out / 'run.json').write_text(json.dumps({
                'commit': sh(['git', 'rev-parse', 'HEAD'], REPO).stdout.strip(), 'dirty': dirty, 'model': MODEL, 'roles': ROLES,
                'client': sh(['claude', '--version'], REPO).stdout.strip()}) + '\n')
        cells = [(request, variant, repeat) for repeat in range(1, args.repeats + 1)
                 for request in (args.only.split(',') if args.only else REQUESTS) for variant in args.variants.split(',')]
        with ThreadPoolExecutor(args.workers) as pool:
            for name in pool.map(lambda cell: run_agent(*cell, args.out), cells):
                print(name, flush=True)
    report(args.out)


if __name__ == '__main__':
    main()
