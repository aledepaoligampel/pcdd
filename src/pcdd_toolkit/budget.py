"""How many test lines a change adds for the code it adds, and the project's limit on that."""
from collections import Counter
import json
import os
import re
import time
from pathlib import Path

from .checks import (CheckError, DEFAULT_IGNORE, HOOK_VARIABLES, exception_path, git, head, ignores_case, layout,
                     matcher, names, valid_settings)

MAX_RATIO, FREE_LINES = 1.0, 100
SHOWN_FILES = 10
# Text that is not code: it must not make room for more tests, nor use it as a fixture.
NOT_CODE = re.compile(r'(?:^|/)(?:\.pcdd|__snapshots__)/|\.(?:md|mdx|markdown|rst|adoc|txt|json|jsonl|ipynb|csv|tsv|xml|svg'
                      r'|snap|ambr|map|lock|lockb|lockfile|resolved|sum|lock\.hcl)$'
                      r'|(?:^|/)(?:pnpm-lock|package-lock|npm-shrinkwrap)[^/]*$', re.I)


def committed(root):
    """{name: blob} of the last commit, relative to the project; links and submodules are left out."""
    output = git(root, 'ls-tree', '-r', '-z', 'HEAD')
    if output is None:
        raise CheckError('Git could not list the changed files')
    found = {}
    for entry in output.split(b'\0'):
        if entry:
            about, name = entry.split(b'\t', 1)
            mode, _, blob = about.split()
            if mode in (b'100644', b'100755'):
                found[os.fsdecode(name)] = blob
    return found


def blobs(root, wanted):
    """Content of each blob, from one call."""
    if not wanted:
        return {}
    import subprocess
    env = {name: value for name, value in os.environ.items() if name not in HOOK_VARIABLES}
    output = subprocess.run(['git', '-C', str(root), 'cat-file', '--batch'], input=b'\n'.join(wanted) + b'\n',
                            capture_output=True, env=env).stdout
    found, at = {}, 0
    for blob in wanted:
        end = output.find(b'\n', at)
        about = output[at:end].split() if end >= 0 else []
        if len(about) != 3:  # For example, a partial clone without network.
            raise CheckError('Git could not read the last commit')
        size = int(about[2])
        found[blob] = output[end + 1:end + 1 + size]
        at = end + size + 2
    return found


def on_disk(path):
    return b'' if path.is_symlink() or not path.is_file() else path.read_bytes()


def code_lines(content):
    if b'\0' in content[:8000]:
        return Counter()
    return Counter(line for line in map(bytes.strip, content.splitlines()) if line)


def settings_in_force(root, config):
    """The settings that have a limit: the current ones and those of the last commit. A change has to
    fit in both, so nothing it does to the configuration loosens the limit it had."""
    found = [config] if config.get('tests') else []
    previous = git(root, 'show', 'HEAD:./.pcdd/config.json')
    try:
        old = json.loads(previous) if previous else {}
        if valid_settings(old) and old.get('tests') and old not in found:
            found.append(old)
    except (ValueError, AttributeError):
        pass
    return found


def allowance(root):
    """The exception recorded for this project on this commit, or None."""
    try:
        data = json.loads(exception_path(root).read_text(encoding='utf-8'))
        mine = data['head'] == head(root) and data['root'] == os.path.realpath(root)
        return data if mine and isinstance(data['lines'], dict) and isinstance(data['note'], str) else None
    except (OSError, ValueError, KeyError, TypeError):
        return None


def replaced_by_case(root, changed, untracked):
    """Names that a rename of only their case left behind: the disk still opens the new file by them."""
    same = Counter(name.casefold() for name in changed)
    twice = [name for name in changed if same[name.casefold()] > 1]
    if not twice:
        return set()
    listed = git(root, 'ls-files', '-z', '--cached')
    if listed is None:
        raise CheckError('Git could not list the changed files')
    kept = set(names(listed)) | untracked
    return {name for name in twice if name not in kept}


def measure(config, states, ignore_case):
    rule = config['tests']
    is_test, ignored = matcher(rule['files'], ignore_case), matcher(config.get('gate_ignore', DEFAULT_IGNORE))
    old, new, grown, tests = Counter(), Counter(), [], 0
    for name, (was, now) in states.items():
        if ignored(name):
            continue
        if is_test(name):
            net = sum(now.values()) - sum(was.values())
            tests += net
            if net > 0:
                grown.append({'path': name, 'lines': net})
        else:
            old += was
            new += now
    code = sum((new - old).values())
    # Rounded first: 0.29 * 100 is a little less than 29.
    limit = int(round(rule.get('free_lines', FREE_LINES) + rule.get('max_ratio', MAX_RATIO) * code, 6))
    # An exception is for the figure of one setting: another one may call different files tests.
    setting = json.dumps([rule, config.get('gate_ignore')], sort_keys=True)
    return {'setting': setting, 'state': 'over' if tests > limit else 'within', 'test_lines': tests, 'code_lines': code, 'limit': limit,
            'files': sorted(grown, key=lambda item: (-item['lines'], item['path']))[:SHOWN_FILES]}


def measures(root, config):
    """The change under each of the settings in force; empty when there is nothing to measure.

    Lines are compared over the whole change, so moving code or tests between files adds nothing."""
    where = layout(root)
    # In a merge, what differs from the last commit is mostly the other branch, measured when it was written.
    if where is None or head(root) is None or (where['git_dir'] / 'MERGE_HEAD').exists():
        return []
    rules = settings_in_force(root, config)
    if not rules:
        return []
    diff = ('--name-only', '-z', '--no-renames', '--relative', '--ignore-submodules=all')
    listed = [git(root, 'diff', *diff, 'HEAD', '--'), git(root, 'diff', '--cached', *diff, 'HEAD', '--'),
              git(root, 'ls-files', '-z', '--others', '--exclude-standard')]
    if None in listed:
        raise CheckError('Git could not list the changed files')
    ignore_case = ignores_case(root)
    changed = [name for name in sorted(set().union(*map(names, listed))) if not NOT_CODE.search(name)]
    gone = replaced_by_case(root, changed, set(names(listed[2]))) if ignore_case else set()
    before = committed(root) if changed else {}
    contents = blobs(root, sorted({before[name] for name in changed if name in before}))
    states = {name: (code_lines(contents[before[name]] if name in before else b''),
                     code_lines(b'' if name in gone else on_disk(Path(root) / name))) for name in changed}
    return [measure(item, states, ignore_case) for item in rules]


def budget_state(root, config, found=None):
    """none: nothing to measure. within or over the limit. allowed: over it, with a recorded reason."""
    found = measures(root, config) if found is None else found
    if not found:
        return {'state': 'none', 'test_lines': 0, 'code_lines': 0, 'limit': None, 'files': [], 'note': None}
    over = [item for item in found if item['state'] == 'over']
    exception = allowance(root) if over else None
    lines = exception['lines'] if exception else {}
    refused = [item for item in over if item['test_lines'] > lines.get(item['setting'], -1)]
    worst = dict(max(refused or over or found, key=lambda item: item['test_lines'] - item['limit']), note=None)
    del worst['setting']
    if over and not refused:
        worst.update(state='allowed', note=exception['note'])
    return worst


def allow(root, config, note):
    note = ' '.join(note.split())
    if not note:
        raise CheckError('An exception needs a reason')
    found = measures(root, config)
    report = budget_state(root, config, found)
    if report['state'] not in ('over', 'allowed'):
        raise CheckError('The tests are within the limit; there is nothing to allow')
    path = exception_path(root)
    lines = {item['setting']: item['test_lines'] for item in found}
    import tempfile
    descriptor, temporary = tempfile.mkstemp(prefix='.pcdd-tests-', dir=path.parent)
    try:
        with os.fdopen(descriptor, 'w', encoding='utf-8') as stream:
            json.dump({'at': time.strftime('%Y-%m-%dT%H:%M:%S%z'), 'note': note, 'lines': lines,
                       'head': head(root), 'root': os.path.realpath(root)}, stream)
        os.replace(temporary, path)
    finally:
        Path(temporary).unlink(missing_ok=True)
    return dict(report, state='allowed', note=note)
