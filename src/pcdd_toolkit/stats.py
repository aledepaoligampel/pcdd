"""Usage statistics, read from the logs that each agent client already keeps. Never writes."""
import csv
from datetime import date
import io
import json
import os
from pathlib import Path
import re

FIELDS = ('input', 'cached_input', 'cache_write', 'output', 'reasoning')
COLUMNS = ('client', 'session', 'agent', 'models', 'started', 'ended', 'requests', 'tool_calls') + FIELDS + ('changes',)
CHANGE = re.compile(r'pcdd/changes/([a-z0-9]+(?:-[a-z0-9]+)*)\.md')


def records(path):
    """JSON objects of a log, one per line. A line or a file that cannot be read is skipped."""
    try:
        with path.open(encoding='utf-8', errors='replace') as stream:
            for line in stream:
                try:
                    value = json.loads(line)
                except ValueError:
                    continue
                if isinstance(value, dict):
                    yield value
    except OSError:
        return


def within(root, cwd):
    if not isinstance(cwd, str) or not cwd:
        return False
    for candidate in {cwd, os.path.realpath(cwd)}:
        try:
            Path(candidate).relative_to(root)
            return True
        except ValueError:
            pass
    return False


def number(value):
    return value if isinstance(value, int) and not isinstance(value, bool) and value >= 0 else None


def add(*values):
    """Sum of what is known; unknown when nothing is, so a missing counter never reads as zero."""
    known = [value for value in values if value is not None]
    return sum(known) if known else None


def row(client, session, agent, models, times, requests, tools, tokens, changes):
    return {'client': client, 'session': session, 'agent': agent, 'models': sorted(models),
            'started': min(times) if times else None, 'ended': max(times) if times else None,
            'requests': requests, 'tool_calls': tools,
            'tokens': tokens or dict.fromkeys(FIELDS), 'changes': sorted(changes)}


def claude_session(path, root):
    inside, session, agent = None, None, None
    used, models, tools, changes, times = {}, set(), set(), set(), []
    for item in records(path):
        if inside is None and 'cwd' in item:
            inside = within(root, item['cwd'])
            if not inside:
                return None
        # Attachments carried over from the parent session keep their old time.
        if item.get('type') in ('user', 'assistant') and isinstance(item.get('timestamp'), str):
            times.append(item['timestamp'])
        session, agent = session or item.get('sessionId'), agent or item.get('agentId')
        message = item.get('message')
        if item.get('type') != 'assistant' or not isinstance(message, dict):
            continue
        # A record the client wrote itself carries tool calls, but its empty counters are not a response.
        if isinstance(message.get('model'), str) and not message['model'].startswith('<'):
            models.add(message['model'])
            if isinstance(message.get('usage'), dict):
                # A response is logged once per content block with the same usage: count it once.
                used[message.get('id') or item.get('uuid')] = message['usage']
        for block in message.get('content') if isinstance(message.get('content'), list) else []:
            if isinstance(block, dict) and block.get('type') == 'tool_use':
                tools.add(block.get('id'))
                changes.update(CHANGE.findall(json.dumps(block.get('input'))))
    if not inside:
        return None
    return {'session': session if isinstance(session, str) else path.stem,
            'agent': agent if isinstance(agent, str) else None,
            'models': models, 'times': times, 'used': used, 'tools': tools, 'changes': changes}


def claude_rows(root):
    base, files = claude_files(root)
    parsed = [item for item in (claude_session(path, root) for path in files) if item]
    # A resumed or forked session starts its file with the earlier responses: each counts in the oldest file.
    parsed.sort(key=lambda item: (min(item['times'], default=''), max(item['times'], default=''),
                                  item['session'], item['agent'] or ''))
    sessions = {}
    for item in parsed:
        # A copy can keep the session of its original: they are one row.
        first = sessions.setdefault((item['session'], item['agent']), item)
        if first is not item:
            first['used'].update(item['used'])
            first['times'] += item['times']
            for field in ('models', 'tools', 'changes'):
                first[field] |= item[field]
    seen, seen_tools, rows = set(), set(), []
    for item in sessions.values():
        fresh = {key: usage for key, usage in item['used'].items() if key not in seen}
        tools = item['tools'] - seen_tools
        seen.update(fresh)
        seen_tools.update(tools)
        tokens = dict.fromkeys(FIELDS)
        if item['used'] and not fresh:
            tokens.update(input=0, cached_input=0, cache_write=0, output=0)  # All of it counted elsewhere.
        for usage in fresh.values():
            read, written = number(usage.get('cache_read_input_tokens')), number(usage.get('cache_creation_input_tokens'))
            details = usage.get('output_tokens_details')
            one = {'input': add(number(usage.get('input_tokens')), read, written),  # Reported apart from the cache.
                   'cached_input': read, 'cache_write': written, 'output': number(usage.get('output_tokens')),
                   'reasoning': number(details.get('thinking_tokens')) if isinstance(details, dict) else None}
            tokens = {field: add(tokens[field], one[field]) for field in FIELDS}
        rows.append(row('claude', item['session'], item['agent'], item['models'], item['times'],
                        len(fresh), len(tools), tokens, item['changes']))
    return base, rows


def codex_session(path, root):
    inside, session, total, requests, tools = None, None, None, 0, 0
    models, changes, times = set(), set(), []
    for item in records(path):
        payload = item.get('payload') if isinstance(item.get('payload'), dict) else {}
        if inside is None and item.get('type') in ('session_meta', 'turn_context') and 'cwd' in payload:
            inside = within(root, payload['cwd'])
            if not inside:
                return None
        if isinstance(item.get('timestamp'), str):
            times.append(item['timestamp'])
        if item.get('type') == 'session_meta':
            session = session or payload.get('id')
        elif item.get('type') == 'turn_context' and isinstance(payload.get('model'), str):
            models.add(payload['model'])
        elif item.get('type') == 'response_item' and str(payload.get('type')).endswith('_call'):
            tools += 1
            changes.update(CHANGE.findall(json.dumps(payload)))
        elif payload.get('type') == 'token_count':
            info = payload.get('info')
            if isinstance(info, dict) and isinstance(info.get('total_token_usage'), dict):
                # A running total of the session: the last one is the session's usage.
                total, requests = info['total_token_usage'], requests + 1
    if not inside:
        return None
    tokens = total and {'input': number(total.get('input_tokens')),  # Already includes the cached part.
                        'cached_input': number(total.get('cached_input_tokens')),
                        'cache_write': number(total.get('cache_write_input_tokens')),
                        'output': number(total.get('output_tokens')),
                        'reasoning': number(total.get('reasoning_output_tokens'))}
    return row('codex', session if isinstance(session, str) else path.stem, None, models, times,
               requests, tools, tokens, changes)


def claude_files(root):
    base = Path(os.environ.get('CLAUDE_CONFIG_DIR') or Path.home() / '.claude') / 'projects'
    slug = re.sub(r'[^A-Za-z0-9]', '-', str(root))
    files = []
    for folder in sorted(base.iterdir()) if base.is_dir() else []:
        if folder.is_dir() and (folder.name == slug or folder.name.startswith(slug + '-')):
            files += sorted(folder.glob('*.jsonl')) + sorted(folder.glob('*/subagents/*.jsonl'))
    return base, files


def codex_files(root):
    base = Path(os.environ.get('CODEX_HOME') or Path.home() / '.codex') / 'sessions'
    return base, sorted(base.rglob('rollout-*.jsonl')) if base.is_dir() else []


def codex_rows(root):
    base, files = codex_files(root)
    return base, [item for item in (codex_session(path, root) for path in files) if item]


def stats_report(root, since=None, change=None):
    try:
        if since is not None and (not re.fullmatch(r'\d{4}-\d{2}-\d{2}', since) or not date.fromisoformat(since)):
            raise ValueError
    except ValueError:
        raise ValueError('Invalid date; use YYYY-MM-DD') from None
    folder = root / 'pcdd' / 'changes'
    known = {path.stem for path in folder.glob('*.md')} if folder.is_dir() else set()
    sessions, sources = [], []
    for client, rows in (('claude', claude_rows), ('codex', codex_rows)):
        base, found = rows(root)
        sources.append({'client': client, 'status': 'read' if base.is_dir() else 'not_found', 'path': str(base)})
        for session in found:
            # A path of another project can name a change that this one does not have.
            session['changes'] = [name for name in session['changes'] if name in known]
            if session['ended'] and not (since and session['ended'][:10] < since):
                sessions.append(session)
    if change:
        # A subagent rarely names the document: its usage belongs to the session that did.
        linked = {(item['client'], item['session']) for item in sessions if change in item['changes']}
        sessions = [item for item in sessions if (item['client'], item['session']) in linked]
    # Its conversations are not kept in a documented text log with token counters.
    sources.append({'client': 'antigravity', 'status': 'unsupported', 'path': None})
    sessions.sort(key=lambda item: (item['started'], item['client'], item['session'], item['agent'] or ''))
    totals = []
    for client in sorted({item['client'] for item in sessions}):
        rows = [item for item in sessions if item['client'] == client]
        totals.append({'client': client, 'sessions': len(rows),
                       'without_usage': sum(all(value is None for value in item['tokens'].values()) for item in rows),
                       'tokens': {field: add(*(item['tokens'][field] for item in rows)) for field in FIELDS}})
    return {'sessions': sessions, 'totals': totals, 'sources': sources}


def stats_csv(report):
    stream = io.StringIO()
    writer = csv.writer(stream, lineterminator='\n')
    writer.writerow(COLUMNS)
    for item in report['sessions']:
        flat = dict(item, **item['tokens'], models=';'.join(item['models']), changes=';'.join(item['changes']))
        writer.writerow(['' if flat[column] is None else flat[column] for column in COLUMNS])
    return stream.getvalue()
