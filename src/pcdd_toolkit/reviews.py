"""Review receipts: which content a review saw, so an edit after it does not pass as reviewed."""
import hashlib
import json
import os
import tempfile
import time
from pathlib import Path

from .checks import CheckError, DEFAULT_IGNORE, file_state, git, head, matcher, names

KEEP = 50


def snapshot(root):
    """State of every file that differs from HEAD, new and deleted ones included, the files that
    cannot be identified by content, and those whose staged version is not the one on disk. The
    documents of a change and the ledger are not the reviewed content."""
    if git(root, 'rev-parse', '--git-dir') is None:
        raise CheckError('The review check needs a Git repository')
    top = git(root, 'rev-parse', '--show-toplevel')
    top = Path(os.path.realpath(os.fsdecode(top.rstrip(b'\n'))))
    start = head(root)
    diff = ('--name-only', '-z', '--no-renames', '--relative', '--ignore-submodules=none')
    staged = git(root, 'diff', '--cached', *diff, start, '--') if start else git(root, 'ls-files', '-z', '--cached')
    listed = [git(root, 'ls-files', '-z', '--others', '--exclude-standard'), staged, git(root, 'diff', *diff, '--')]
    if start:
        listed.append(git(root, 'diff', *diff, start, '--'))
    if None in listed:
        raise CheckError('Git could not list the changed files')
    # The lock exists only while this very command runs.
    ignored, files, unidentified = matcher(DEFAULT_IGNORE + ['.pcdd/lock']), {}, []
    for name in sorted(set().union(*map(names, listed))):
        if ignored(name):
            continue
        files[name], known = state_of(root, top, name)
        if not known:
            unidentified.append(name)
    # A commit takes the staged version: when it is not the one on disk, or the file was taken out
    # of the index, no review of the disk covers it.
    mixed = sorted(name for name in set(names(listed[1])) & (set(names(listed[2])) | set(names(listed[0])))
                   if name in files)
    return files, unidentified, mixed


def state_of(root, top, name):
    """Content of a file as the receipt keeps it, and whether it could be read as content. A nested
    repository or a link out of the project cannot, but Git commits what it points to, so that is
    what the review saw."""
    state = file_state(root / name, top)
    return (reference(root / name), False) if state is None else (state.hex(), True)


def reference(path):
    if path.is_symlink():
        return 'link ' + os.readlink(path)
    commit = git(path, 'rev-parse', 'HEAD') if path.is_dir() else None
    if commit:
        dirty = git(path, 'status', '--porcelain', '-z') or b''
        return 'repository ' + commit.decode().strip() + ' ' + hashlib.sha256(dirty).hexdigest()
    return 'other'


def receipts_path(root):
    folder = git(root, 'rev-parse', '--git-common-dir')
    return (root / os.fsdecode(folder.rstrip(b'\n'))).resolve() / 'pcdd-review.json'


def load(path):
    try:
        data = json.loads(path.read_text(encoding='utf-8'))
        return [item for item in data if isinstance(item.get('files'), dict)]
    except (OSError, ValueError, AttributeError, TypeError):
        return []


def review_state(root):
    """clean: nothing differs from HEAD. passed: a review saw exactly this content. stale: it saw
    something else, and `stale` names the files. none: no review of this work."""
    files, unidentified, mixed = snapshot(root)
    commit, here = head(root), os.path.realpath(root)
    top = Path(os.path.realpath(os.fsdecode(git(root, 'rev-parse', '--show-toplevel').rstrip(b'\n'))))
    report = {'state': 'clean' if not files else 'none', 'files': len(files), 'stale': [],
              'unidentified': unidentified, 'reviewed_at': None, 'note': None}
    # A review of work on another commit, or in another project of the same repository, is about
    # another change.
    local = [item for item in load(receipts_path(root)) if item.get('root') == here]
    mine = [item for item in local if item.get('head') == commit]
    # Part of the reviewed work may be committed already: the review still covers the rest when
    # what is left, and what was committed, is exactly what it saw.
    for receipt in reversed([item for item in local if item not in mine] if files and not mixed else []):
        # A review taken before the first commit comes before every commit.
        if ((receipt.get('head') is None
             or git(root, 'merge-base', '--is-ancestor', str(receipt['head']), 'HEAD') is not None)
                and all(receipt['files'].get(name) == state for name, state in files.items())
                and all(state_of(root, top, name)[0] == state for name, state in receipt['files'].items()
                        if name not in files)):
            return dict(report, state='passed', reviewed_at=receipt.get('at'), note=receipt.get('note'))
    for receipt in reversed(mine if files else []):
        differing = sorted({name for name in set(files) | set(receipt['files'])
                            if files.get(name) != receipt['files'].get(name)} | set(mixed))
        found = dict(report, reviewed_at=receipt.get('at'), note=receipt.get('note'))
        if not differing:
            return dict(found, state='passed')
        if report['state'] == 'none':
            report = dict(found, state='stale', stale=differing)
    return report


def record_review(root, note, write_line):
    """Saves the receipt after `write_line(report)` wrote the ledger, so one never exists without the other."""
    files, unidentified, mixed = snapshot(root)
    if not files:
        raise CheckError('Nothing to review: no file differs from the last commit')
    if mixed:
        raise CheckError('Staged content differs from the files on disk; stage or unstage first: ' + ', '.join(mixed))
    stamp = time.strftime('%Y-%m-%dT%H:%M:%S%z')
    report = {'state': 'passed', 'files': len(files), 'stale': [], 'unidentified': unidentified, 'reviewed_at': stamp,
              'note': note, 'id': hashlib.sha256(json.dumps(files, sort_keys=True).encode()).hexdigest()[:8]}
    write_line(report)
    path = receipts_path(root)
    data = (load(path) + [{'at': stamp, 'note': note, 'head': head(root), 'root': os.path.realpath(root),
                           'files': files}])[-KEEP:]
    descriptor, temporary = tempfile.mkstemp(prefix='.pcdd-review-', dir=path.parent)
    try:
        with os.fdopen(descriptor, 'w', encoding='utf-8') as stream:
            json.dump(data, stream)
        os.replace(temporary, path)
    finally:
        Path(temporary).unlink(missing_ok=True)
    return report
