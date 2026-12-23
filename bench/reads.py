"""What each benchmark agent read, from its Claude Code log. Usage: python3 reads.py <results.json> [logs dir].

Counts the project files named in the agent's shell commands and Read calls: an estimate of its reads,
not a measurement of tokens. A file named twice counts as read twice.
"""
import glob
import json
import os
import re
import shlex
import sys

results = json.load(open(sys.argv[1]))
logs = sys.argv[2] if len(sys.argv) > 2 else os.path.expanduser('~/.claude/projects')
KINDS = (('instructions', r'(^|/)(AGENTS|CLAUDE)\.md$|^\.pcdd/core\.md$|/skills/'), ('rules', r'^docs/|^pcdd/specs/'),
         ('changes', r'^pcdd/(changes/|reviews\.md)'), ('tests', r'^tests/'), ('code', r''))


def commands(agent):
    for path in glob.glob(os.path.join(logs, '*', '*', 'subagents', 'agent-' + agent + '.jsonl')):
        for line in open(path, encoding='utf-8', errors='replace'):
            try:
                message = json.loads(line).get('message')
            except ValueError:
                continue
            for block in message.get('content', []) if isinstance(message, dict) and isinstance(message.get('content'), list) else []:
                if isinstance(block, dict) and block.get('type') == 'tool_use' and isinstance(block.get('input'), dict):
                    if block.get('name') == 'Read':
                        yield [str(block['input'].get('file_path', ''))]
                    elif block.get('name') == 'Bash':
                        text = str(block['input'].get('command', ''))
                        try:
                            yield shlex.split(text.replace(';', ' ').replace('&&', ' ').replace('|', ' '))
                        except ValueError:
                            yield text.split()


def files(tokens, root):
    for token in tokens:
        path = token if os.path.isabs(token) else os.path.join(root, token)
        for found in glob.glob(path) if any(mark in path for mark in '*?[') else [path]:
            found = os.path.realpath(found)
            if os.path.isfile(found) and found.startswith(os.path.realpath(root) + os.sep) and '/.git/' not in found:
                yield os.path.relpath(found, os.path.realpath(root))


rows = {}
for name, cell in sorted(results['cells'].items()):
    root = cell.get('dir') or os.path.join(os.path.dirname(next(iter(
        c['dir'] for c in results['cells'].values() if c.get('dir')), '')), cell['variant'])
    counts = {}
    for tokens in commands(cell['agentId']):
        for path in files(tokens, root):
            counts[path] = counts.get(path, 0) + 1
    by_kind = {kind: 0 for kind, _ in KINDS}
    repeated = 0
    for path, times in counts.items():
        size = os.path.getsize(os.path.join(root, path)) // 4  # About four bytes per token.
        kind = next(kind for kind, pattern in KINDS if re.search(pattern, path))
        by_kind[kind] += size * times
        repeated += size * (times - 1)
    rows[name] = {'files': len(counts), 'reads': sum(counts.values()), 'tokens': sum(by_kind.values()),
                  'repeated': repeated, **by_kind}
json.dump(rows, sys.stdout, indent=1)
