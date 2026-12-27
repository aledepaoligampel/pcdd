"""Project gate with reusable results, and the minimum risk level of a change."""
import json
import os
import re
import stat
import sys
import time
from pathlib import Path

from . import __version__

KEEP_SECONDS = 24 * 3600  # Bounds changes in the machine that the inputs do not show.
KEEP_RECEIPTS = 50
SHOWN_LINES, SHOWN_SIZE = 60, 8000  # Of a failure; test tools say what failed at the end.
DRAIN_SECONDS = 1  # For what helpers of a command, such as tee, still write when it has ended.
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


def valid_tests(value):
    def number(name, kinds):
        found = value.get(name, 0)
        return isinstance(found, kinds) and not isinstance(found, bool) and 0 <= found <= 1000000
    return (isinstance(value, dict) and set(value) <= {'files', 'max_ratio', 'free_lines'}
            and bool(value.get('files')) and globs(value['files'])
            and number('max_ratio', (int, float)) and number('free_lines', int))


def valid_settings(config):
    inputs, risk = config.get('gate_inputs', {}), config.get('risk', {})
    return (config.get('schema') == 1 and strings(config.get('gate'))
            and strings(config.get('database_gate', [])) and globs(config.get('gate_ignore', []))
            and isinstance(inputs, dict) and set(inputs) <= {'files', 'env', 'commands'}
            and all(strings(value) for value in inputs.values())
            and not any(re.search(r'[*?]', name) for name in inputs.get('files', []))
            and isinstance(risk, dict) and set(risk) <= set(LEVELS)
            and all(globs(value) for value in risk.values())
            and ('tests' not in config or valid_tests(config['tests'])))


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


# Starting Git is most of what a command costs. A command that writes nothing asks it each thing
# once; one that runs the gate asks again, because the files can change while it runs.
MEMO = {}
remember = False


def git(root, *args):
    """Output bytes, or None when Git is missing or the command fails."""
    key = (str(root), args)
    if remember and key in MEMO:
        return MEMO[key]
    import subprocess
    env = {name: value for name, value in os.environ.items() if name not in HOOK_VARIABLES}
    try:
        result = subprocess.run(['git', '-C', str(root), *args], capture_output=True, env=env)
    except OSError:
        return None
    output = result.stdout if result.returncode == 0 else None
    if remember:
        MEMO[key] = output
    return output


def layout(root):
    """Git folder, common folder and top of the work tree, from one call; None outside a work tree."""
    key = (str(root), 'layout')
    if key not in MEMO:  # These do not change while a command runs.
        output = git(root, 'rev-parse', '--git-dir', '--git-common-dir', '--show-toplevel')
        lines = os.fsdecode(output).split('\n') if output else []
        MEMO[key] = None if len(lines) < 3 else {
            'git_dir': (Path(root) / lines[0]).resolve(), 'common_dir': (Path(root) / lines[1]).resolve(),
            'top': Path(os.path.realpath(lines[2]))}
    return MEMO[key]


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
    import hashlib
    content = hashlib.sha256()
    with path.open('rb') as stream:
        for block in iter(lambda: stream.read(1 << 20), b''):
            content.update(block)
    return (b'exec ' if info.st_mode & 0o111 else b'file ') + content.digest()


def fingerprint(root, config):
    """Identifies everything the gate declares or Git shows; None when that is not possible."""
    import hashlib
    import platform
    import subprocess
    where = layout(root)
    if not where:
        return None
    top = where['top']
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
    where = layout(root)
    return where['common_dir'] / 'pcdd-gate.json' if where else None


def exception_path(root):
    """Where `pcdd tests --allow` keeps the reason to pass the test limit."""
    return layout(root)['git_dir'] / 'pcdd-tests.json'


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
    import tempfile
    descriptor, temporary = tempfile.mkstemp(prefix='.pcdd-gate-', dir=path.parent)
    try:
        with os.fdopen(descriptor, 'w', encoding='utf-8') as stream:
            json.dump(data, stream)
        os.replace(temporary, path)
    finally:
        Path(temporary).unlink(missing_ok=True)


def covers(root, receipt, current):
    """A gate by differences tests less from a later commit, so a result is valid only from
    the commit where it ran or its descendants."""
    commit = receipt['head']
    return (commit is None or commit == current
            or git(root, 'merge-base', '--is-ancestor', str(commit), 'HEAD') is not None)


def stamp(seconds):
    return time.strftime('%Y-%m-%dT%H:%M:%S%z', time.localtime(seconds))


def open_log(root):
    """A new file for the output, its path, and the path it must end at, which is the one of the previous
    run: in the Git folder of this work tree or, when there is none or it cannot be written, in the
    system's temporary folder, with no final path. Without either, None: the output is printed as it comes."""
    import tempfile
    where = layout(root)
    try:
        temporary = Path(tempfile.gettempdir()).resolve()
        # Python falls back to the current folder, where the log would be one more file of the project.
        if temporary in (Path(os.getcwd()).resolve(), Path(root).resolve()):
            temporary = None
    except OSError:  # None can be written, or the current folder no longer exists.
        temporary = None
    for folder in ([where['git_dir']] if where else []) + ([temporary] if temporary else []):
        try:
            descriptor, name = tempfile.mkstemp(prefix='pcdd-gate-', suffix='.log', dir=folder)
            stream = os.fdopen(descriptor, 'w+b')
        except OSError:  # For example, a sandbox where the Git folder is read-only.
            continue
        if folder is temporary:
            return stream, Path(name), None
        final = folder / 'pcdd-gate.log'
        try:
            os.replace(name, final)
            return stream, final, final
        except OSError:  # Windows does not rename an open file: settle_log does it once closed.
            return stream, Path(name), final
    return None, None, None


def settle_log(log, final, whole, failed):
    """Where the closed log ends up, or None when it is not kept."""
    if log == final:
        return log if whole else None
    if whole and final:
        try:
            os.replace(log, final)
            return final
        except OSError:  # For example, someone reads the previous one on Windows.
            pass
    if whole and failed:
        return log
    log.unlink(missing_ok=True)
    return None


class Recorder:
    """Runs commands and copies what they write to a log. They all write to one pipe that stays open
    until the gate ends, so a server that one starts lives for the next ones. A file would not do: on
    Linux, a script that writes to /dev/stderr by name would empty it."""

    def __init__(self, stream):
        import threading
        self.stream, self.whole, self.closed = stream, True, False
        self.recent, self.mark, self.last, self.output = bytearray(), None, b'', b''
        self.turn, self.reached = threading.Lock(), threading.Event()
        self.source, self.target = os.pipe()
        self.reader = threading.Thread(target=self.copy, daemon=True)
        self.reader.start()

    def copy(self):
        while True:
            block = os.read(self.source, 1 << 16)
            with self.turn:
                if not block or self.closed:
                    return
                self.save(block)
                self.recent += block
                at = self.recent.find(self.mark) if self.mark else -1
                if at >= 0:
                    self.output, self.mark = bytes(self.recent[:at]), None
                    self.reached.set()
                if len(self.recent) > 1 << 21:
                    del self.recent[:-(1 << 20)]

    def save(self, block):
        try:
            self.stream.write(block)
            self.stream.flush()
        except OSError:  # For example, a full disk. Reading goes on, or the command would wait forever.
            self.whole = False

    def run(self, command, **options):
        """Exit code; the output up to the moment the command ended stays in self.output."""
        import subprocess
        with self.turn:
            self.save(('$ ' + command + '\n').encode('utf-8', 'surrogateescape'))
            self.recent.clear()
        if hasattr(os, 'set_blocking') and os.name != 'nt':  # An earlier command may have changed it for all.
            os.set_blocking(self.target, True)
        # Nobody sees a question asked here, so it gets no answer instead of waiting for one.
        code = subprocess.run(command, stdin=subprocess.DEVNULL, stdout=self.target, stderr=subprocess.STDOUT,
                              **options).returncode
        # What it wrote is already in the pipe, before this mark; what others write later is not its own.
        mark = f'\n[exit {code}, {os.urandom(4).hex()}]\n'.encode()
        with self.turn:
            self.mark = self.last = mark
            self.reached.clear()
        while True:
            try:
                os.write(self.target, mark)
                break
            except BlockingIOError:  # A process that shares the pipe made it non-blocking, and it is full.
                time.sleep(0.01)
        self.reached.wait()
        return code

    def drain(self):
        """Waits a moment for the helpers of the last command, and returns its output and what they wrote
        after it ended: nothing if something still holds the pipe, such as a server."""
        os.close(self.target)
        self.target = None
        self.reader.join(DRAIN_SECONDS)
        if self.reader.is_alive():
            return self.output, b''
        # Without the mark, what came later was so much that only its end is still in memory.
        before, found, after = bytes(self.recent).partition(self.last)
        return self.output, after if found else before

    def close(self):
        with self.turn:
            self.closed = True
            if self.target is not None:
                os.close(self.target)
            try:
                self.stream.close()
            except OSError:
                self.whole = False


def still_there(stream, path):
    """False when another gate that started later put its log in the place of this one."""
    try:
        return os.path.samestat(os.fstat(stream.fileno()), path.stat())
    except OSError:
        return False


def tail(output, count, size):
    """The last lines, within a bounded size. Of a line that rewrites itself, such as a progress bar,
    only what a terminal would end up showing."""
    lines = output.decode('utf-8', 'replace').replace('\r\n', '\n').rstrip('\n').split('\n')
    return '\n'.join(line.rstrip('\r').rpartition('\r')[2] for line in lines[-count:])[-size:]


def ending(output, late):
    """The end of a failure. The reason may be in either part, so neither pushes the other out."""
    shown = tail(output, SHOWN_LINES, SHOWN_SIZE)
    if not late.strip():
        return shown
    late = tail(late, max(SHOWN_LINES // 2, SHOWN_LINES - len(shown.splitlines())),
                max(SHOWN_SIZE // 2, SHOWN_SIZE - len(shown)))
    if not shown:
        return late
    return tail(output, max(1, SHOWN_LINES - len(late.splitlines())), max(1, SHOWN_SIZE - len(late))) + '\n' + late


def run_gate(root, config, database=False, force=False, machine=False, announce=None):
    if os.environ.get('PCDD_GATE'):
        raise CheckError('The gate cannot run inside itself; remove pcdd gate from its commands')
    commands = config.get('database_gate', []) if database else config['gate']
    if not commands:
        raise CheckError('No gate commands configured')
    budget = {}

    def over_budget():
        from .budget import budget_state
        measured = budget_state(root, config)
        budget.update({} if measured['state'] == 'none' else {'tests': measured})
        return measured['state'] == 'over'

    refused = {'result': 'failed', 'saved': False, 'reason': 'tests', 'commands': [], 'output': None, 'log': None}
    # Before a saved result: the limit depends on the last commit, not only on the content that passed.
    if not database and 'tests' in config and over_budget():
        return dict(refused, **budget)
    # A database's state cannot be identified, so its checks always run.
    key = None if database else fingerprint(root, config)
    path = receipts_path(root) if key else None
    commit = head(root)
    if key and not force:
        receipt = load_receipts(path).get(key)
        # A later commit may have set a limit that this change removes; on the same one it was measured then,
        # and only an exception is left to say.
        if (receipt and 'tests' not in config and (receipt['head'] != commit or exception_path(root).exists())
                and over_budget()):
            return dict(refused, **budget)
        if receipt and covers(root, receipt, commit):
            return {'result': 'reused', 'passed_at': stamp(receipt['passed_at']), 'commands': [], **budget}
    # A limit that only the last commit has: this change removes it.
    if not database and 'tests' not in config and over_budget():
        return dict(refused, **budget)
    import subprocess
    report = {'result': 'passed', 'saved': False, 'reason': None, 'commands': [], 'output': None, 'log': None, **budget}
    # A person at a terminal watches it run, and a CI job keeps its own log. Anyone else, such as an
    # agent, reads all that is printed: it gets the end of a failure, and the rest stays in a file.
    live = bool(os.environ.get('CI')) or (not machine and sys.stdout.isatty())
    stream, log, final = (None, None, None) if live else open_log(root)
    recorder = Recorder(stream) if stream else None
    finished = False
    try:
        if recorder and announce:  # Before anything runs: a gate that hangs may be killed without a word.
            announce(log)
        for command in commands:
            started = time.monotonic()
            options = {'shell': True, 'cwd': root, 'env': dict(os.environ, PCDD_GATE='1')}
            if recorder:
                code = recorder.run(command, **options)
            else:
                code = subprocess.run(command, stdout=sys.stderr if machine else None, **options).returncode
            report['commands'].append({'command': command, 'exit_code': code,
                                       'seconds': round(time.monotonic() - started, 1)})
            if code:
                report['result'] = 'failed'
                break
        if recorder:
            output, late = recorder.drain()
            if report['result'] == 'failed':
                report['output'] = ending(output, late)
        finished = True
    finally:
        if recorder:
            there = still_there(stream, log)
            recorder.close()
            # An interrupted run keeps its log too: it was announced, and it says what was running.
            kept = settle_log(log, final, there and recorder.whole, not finished or report['result'] == 'failed')
            report['log'] = str(kept) if kept else None
    if report['result'] == 'failed':
        return report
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


def ignores_case(root):
    return (git(root, 'config', '--type=bool', 'core.ignorecase') or b'').strip() == b'true'


def risk_floor(root, config, base=None):
    if layout(root) is None:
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
    ignore_case = ignores_case(root)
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
