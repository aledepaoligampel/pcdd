"""Project gate with reusable results, and the minimum risk level of a change."""
import hashlib
import json
import os
import platform
import re
import stat
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from . import __version__

KEEP_SECONDS = 24 * 3600  # Bounds changes in the machine that the inputs do not show.
KEEP_RECEIPTS = 50
DEFAULT_IGNORE = ['pcdd/changes/**', 'pcdd/reviews.md']
LEVELS = ('medium', 'high')
# Git exports these to hooks; with them, the folder passed to git -C is misread.
HOOK_VARIABLES = ('GIT_DIR', 'GIT_WORK_TREE', 'GIT_INDEX_FILE', 'GIT_PREFIX', 'GIT_COMMON_DIR')


class CheckError(Exception):
    """A setting or repository state that prevents the check; reported like any conflict."""


def strings(value):
    return isinstance(value, list) and all(isinstance(item, str) and item for item in value)


def globs(value):
    """Only * and ? are special; syntax that would never match is an error, not a silent miss."""
    return strings(value) and not any(re.search(r'[\[\]{}]|^\s*!', item) for item in value)


def valid_settings(config):
    inputs, risk = config.get('gate_inputs', {}), config.get('risk', {})
    return (config.get('schema') == 1 and strings(config.get('gate'))
            and strings(config.get('database_gate', [])) and globs(config.get('gate_ignore', []))
            and isinstance(inputs, dict) and set(inputs) <= {'files', 'env', 'commands'}
            and all(strings(value) for value in inputs.values())
            and not any(re.search(r'[*?]', name) for name in inputs.get('files', []))
            and isinstance(risk, dict) and set(risk) <= set(LEVELS)
            and all(globs(value) for value in risk.values()))


def matcher(patterns, ignore_case=False):
    """Project-relative globs: * stays inside a folder, ** crosses folders, a bare path
    also covers everything under it."""
    parts = []
    for pattern in patterns:
        body = ''
        pattern = '/'.join(part for part in pattern.strip().split('/') if part not in ('', '.'))
        for token in re.findall(r'\*\*/|\*\*|\*|\?|[^*?]+', pattern):
            body += {'**/': '(?:.*/)?', '**': '.*', '*': '[^/]*', '?': '[^/]'}.get(token) or re.escape(token)
        parts.append(body + '(?:/.*)?' if body else '.*')
    return re.compile('|'.join(parts), re.S | (re.I if ignore_case else 0)).fullmatch if parts else lambda name: None


def git(root, *args):
    """Output bytes, or None when Git is missing or the command fails."""
    env = {name: value for name, value in os.environ.items() if name not in HOOK_VARIABLES}
    try:
        result = subprocess.run(['git', '-C', str(root), *args], capture_output=True, env=env)
    except OSError:
        return None
    return result.stdout if result.returncode == 0 else None


def names(output):
    return [os.fsdecode(name) for name in output.split(b'\0') if name]


def head(root):
    output = git(root, 'rev-parse', '--verify', '-q', 'HEAD^{commit}')
    return output.decode().strip() if output else None


def file_state(path, top):
    """Type, executable bit and content, also of what a link points to; None for what cannot
    be identified by content. A link to a folder is covered by its files only if Git lists them."""
    try:
        info = path.lstat()
    except (FileNotFoundError, NotADirectoryError):
        return b'absent'
    if stat.S_ISLNK(info.st_mode):
        target = Path(os.path.realpath(path))
        try:
            folder = target.is_dir()
            state = None if folder else b'loop' if target.is_symlink() else file_state(target, top)
        except OSError:
            return None
        if folder and top in target.parents and git(top, 'check-ignore', '-q', str(target)) is None:
            state = b'folder'
        return None if state is None else b'link ' + os.fsencode(os.readlink(path)) + b' ' + state
    if not stat.S_ISREG(info.st_mode):
        return None
    content = hashlib.sha256()
    with path.open('rb') as stream:
        for block in iter(lambda: stream.read(1 << 20), b''):
            content.update(block)
    return (b'exec ' if info.st_mode & 0o111 else b'file ') + content.digest()


def fingerprint(root, config):
    """Identifies everything the gate declares or Git shows; None when that is not possible."""
    top = git(root, 'rev-parse', '--show-toplevel')
    if not top:
        return None
    top = Path(os.path.realpath(os.fsdecode(top.rstrip(b'\n'))))
    listed = git(top, 'ls-files', '-z', '--cached', '--others', '--exclude-standard')
    if listed is None:
        return None
    prefix = os.path.relpath(os.path.realpath(root), top).replace(os.sep, '/')
    prefix = '' if prefix == '.' else prefix + '/'
    ignored = matcher(prefix + pattern for pattern in config.get('gate_ignore', DEFAULT_IGNORE))
    total = hashlib.sha256()

    def add(*values):
        for value in values:
            value = value if isinstance(value, bytes) else os.fsencode(value)
            total.update(str(len(value)).encode() + b':' + value)

    # Another worktree has its own installed dependencies.
    add(__version__, sys.platform, platform.machine(), json.dumps(config['gate']), str(top), prefix)
    for name in sorted(set(names(listed))):
        if ignored(name):
            continue
        state = file_state(top / name, top)
        if state is None:  # A submodule or nested repository.
            return None
        add(name, state)
    inputs = config.get('gate_inputs', {})
    for name in inputs.get('files', []):
        state = file_state(root / name, top)
        if state is None:
            return None
        add('file', name, state)
    for name in inputs.get('env', []):
        add('env', name, 'unset' if name not in os.environ else 'set ' + os.environ[name])
    for command in inputs.get('commands', []):
        result = subprocess.run(command, shell=True, cwd=root, capture_output=True)
        if result.returncode:
            raise CheckError('Gate input command failed: ' + command)
        add('command', command, result.stdout, result.stderr)
    return total.hexdigest()


def receipts_path(root):
    folder = git(root, 'rev-parse', '--git-common-dir')
    return (root / os.fsdecode(folder.rstrip(b'\n'))).resolve() / 'pcdd-gate.json' if folder else None


def load_receipts(path):
    """Valid, recent results. Anything unreadable only means running the gate again."""
    try:
        data = json.loads(path.read_text(encoding='utf-8'))
        now = time.time()
        return {key: value for key, value in data.items()
                if 0 <= now - value['passed_at'] < KEEP_SECONDS and 'head' in value}
    except (OSError, ValueError, AttributeError, KeyError, TypeError):
        return {}


def save_receipt(path, key, commit):
    data = load_receipts(path)
    data[key] = {'passed_at': time.time(), 'head': commit}
    data = dict(sorted(data.items(), key=lambda item: item[1]['passed_at'])[-KEEP_RECEIPTS:])
    descriptor, temporary = tempfile.mkstemp(prefix='.pcdd-gate-', dir=path.parent)
    try:
        with os.fdopen(descriptor, 'w', encoding='utf-8') as stream:
            json.dump(data, stream)
        os.replace(temporary, path)
    finally:
        Path(temporary).unlink(missing_ok=True)


def covers(root, receipt):
    """A gate by differences tests less from a later commit, so a result is valid only from
    the commit where it ran or its descendants."""
    commit = receipt['head']
    return commit is None or git(root, 'merge-base', '--is-ancestor', str(commit), 'HEAD') is not None


def stamp(seconds):
    return time.strftime('%Y-%m-%dT%H:%M:%S%z', time.localtime(seconds))


def run_gate(root, config, database=False, force=False, machine=False):
    if os.environ.get('PCDD_GATE'):
        raise CheckError('The gate cannot run inside itself; remove pcdd gate from its commands')
    commands = config.get('database_gate', []) if database else config['gate']
    if not commands:
        raise CheckError('No gate commands configured')
    # A database's state cannot be identified, so its checks always run.
    key = None if database else fingerprint(root, config)
    path = receipts_path(root) if key else None
    commit = head(root)
    if key and not force:
        receipt = load_receipts(path).get(key)
        if receipt and covers(root, receipt):
            return {'result': 'reused', 'passed_at': stamp(receipt['passed_at']), 'commands': []}
    report = {'result': 'passed', 'saved': False, 'reason': None, 'commands': []}
    for command in commands:
        started = time.monotonic()
        code = subprocess.run(command, shell=True, cwd=root, env=dict(os.environ, PCDD_GATE='1'),
                              stdout=sys.stderr if machine else None).returncode
        report['commands'].append({'command': command, 'exit_code': code,
                                   'seconds': round(time.monotonic() - started, 1)})
        if code:
            return dict(report, result='failed')
    if database:
        report['reason'] = 'database'
    elif not key:
        report['reason'] = 'not_identifiable'
    elif fingerprint(root, config) != key or head(root) != commit:
        report['reason'] = 'inputs_changed'
    else:
        try:
            save_receipt(path, key, commit)
            report['saved'] = True
        except OSError:  # For example, a sandbox where the Git folder is read-only.
            report['reason'] = 'not_writable'
    return report


def risk_floor(root, config, base=None):
    if git(root, 'rev-parse', '--git-dir') is None:
        raise CheckError('The risk check needs a Git repository')
    start = head(root)
    if base is not None:
        output = git(root, 'merge-base', base, 'HEAD') if not base.startswith('-') else None
        if not output:
            raise CheckError('Unknown base commit: ' + base)
        start = output.decode().strip()
    others = git(root, 'ls-files', '-z', '--others', '--exclude-standard')
    diff = ('--name-only', '-z', '--no-renames', '--relative', '--ignore-submodules=none')
    # Staged content can differ from the files on disk, and it is what a commit takes.
    tracked = ([git(root, 'diff', *diff, start, '--'), git(root, 'diff', '--cached', *diff, start, '--')]
               if start else [git(root, 'ls-files', '-z', '--cached')])
    if others is None or None in tracked:
        raise CheckError('Git could not list the changed files')
    changed = sorted(set(names(others)).union(*map(names, tracked)))
    ignore_case = (git(root, 'config', '--type=bool', 'core.ignorecase') or b'').strip() == b'true'
    rules = config.get('risk', {})
    before = {}
    previous = git(root, 'show', start + ':./.pcdd/config.json') if start else None
    if previous:
        try:
            old = json.loads(previous)
            before = old.get('risk', {}) if valid_settings(old) else {}
        except (ValueError, AttributeError):
            before = {}
    matches = {}
    for level in LEVELS:
        # The rules of the base also apply: a change cannot lower its own floor.
        found = matcher(rules.get(level, []) + before.get(level, []), ignore_case)
        matches[level] = [name for name in changed if found(name)]
    configured = any(rules.values()) or any(before.values())
    level = 'high' if matches['high'] else 'medium' if matches['medium'] else 'low'
    return {'level': level if configured else None, 'matches': matches, 'changed': len(changed),
            'rules_changed': bool(previous) and before != rules}
