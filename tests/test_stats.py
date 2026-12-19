import csv
import io
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import unittest

CLI = Path(__file__).resolve().parents[1] / 'pcdd.py'


def usage(new, read, written, out, thinking=None):
    data = {'input_tokens': new, 'cache_read_input_tokens': read,
            'cache_creation_input_tokens': written, 'output_tokens': out}
    if thinking is not None:
        data['output_tokens_details'] = {'thinking_tokens': thinking}
    return data


class StatsTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.home = Path(temp.name).resolve()
        self.root = self.home / 'project'
        self.root.mkdir()
        self.claude, self.codex = self.home / 'claude', self.home / 'codex'
        self.env = dict(os.environ, XDG_CONFIG_HOME=str(self.home / 'config'), HOME=str(self.home),
                        CLAUDE_CONFIG_DIR=str(self.claude), CODEX_HOME=str(self.codex))
        self.run_cli('init')

    def run_cli(self, *args, ok=True, machine=True):
        command = [sys.executable, str(CLI)] + (['--json'] if machine else ['--lang', 'en'])
        result = subprocess.run(command + ['--project', str(self.root), *args], env=self.env,
                                capture_output=True, text=True)
        self.assertEqual(result.returncode == 0, ok, result.stdout + result.stderr)
        return json.loads(result.stdout) if machine else result.stdout

    def change(self, *names):
        for name in names:
            path = self.root / 'pcdd/changes' / (name + '.md')
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text('# ' + name + '\n', encoding='utf-8')

    def lines(self, path, items):
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(''.join(json.dumps(item) + '\n' for item in items) + 'not json\n', encoding='utf-8')

    def claude_file(self, name, items, cwd=None, folder=None, session=None):
        cwd = str(cwd or self.root)
        slug = re.sub(r'[^A-Za-z0-9]', '-', folder or cwd)
        self.lines(self.claude / 'projects' / slug / name,
                   [dict(item, cwd=cwd, sessionId=session or name.split('/')[0].replace('.jsonl', '')) for item in items])

    def assistant(self, message, stamp, used, content=(), model='model-a', **extra):
        return dict({'type': 'assistant', 'timestamp': stamp,
                     'message': dict({'id': message, 'model': model, 'content': list(content)},
                                     **({'usage': used} if used else {}))}, **extra)

    def codex_file(self, name, cwd, totals, calls=()):
        items = [{'timestamp': '2026-12-02T09:00:00.000Z', 'type': 'session_meta',
                  'payload': {'id': name, 'cwd': str(cwd)}},
                 {'timestamp': '2026-12-02T09:00:01.000Z', 'type': 'turn_context', 'payload': {'model': 'model-x'}}]
        items += [{'timestamp': '2026-12-02T09:00:02.000Z', 'type': 'response_item',
                   'payload': {'type': 'function_call', 'arguments': call}} for call in calls]
        items += [{'timestamp': '2026-12-02T09:0%d:00.000Z' % (index + 1), 'type': 'event_msg',
                   'payload': {'type': 'token_count', 'info': info and {'total_token_usage': info}}}
                  for index, info in enumerate(totals)]
        self.lines(self.codex / 'sessions/2026/12/02' / ('rollout-' + name + '.jsonl'), items)

    def test_claude_counts_each_request_once_and_keeps_the_provider_definitions(self):
        self.change('demo-change', 'only-mentioned')
        edit = {'type': 'tool_use', 'id': 't1', 'name': 'Edit',
                'input': {'file_path': str(self.root / 'pcdd/changes/demo-change.md'),
                          # A path of another project names no change of this one.
                          'note': '/elsewhere/pcdd/changes/not-here.md'}}
        self.claude_file('s1.jsonl', [
            {'type': 'user', 'timestamp': '2026-12-01T10:00:00.000Z'},
            # One response is logged once per content block, with the same usage each time.
            self.assistant('m1', '2026-12-01T10:00:05.000Z', usage(10, 1000, 200, 50, 20),
                           [{'type': 'text', 'text': 'see pcdd/changes/only-mentioned.md'}]),
            self.assistant('m1', '2026-12-01T10:00:06.000Z', usage(10, 1000, 200, 50, 20), [edit]),
            self.assistant('m2', '2026-12-01T10:05:00.000Z', usage(5, 2000, 0, 30, 0)),
            # A record the client wrote itself, with empty counters, is not a response of a model.
            self.assistant('m3', '2026-12-01T10:06:00.000Z', usage(0, 0, 0, 0),
                           [{'type': 'tool_use', 'id': 't2', 'name': 'Read', 'input': {}}], model='<synthetic>')])
        report = self.run_cli('stats')
        self.assertEqual(len(report['sessions']), 1)
        row = report['sessions'][0]
        self.assertEqual(row['tokens'], {'input': 3215, 'cached_input': 3000, 'cache_write': 200,
                                         'output': 80, 'reasoning': 20})
        self.assertEqual((row['client'], row['session'], row['agent'], row['models'], row['requests'],
                          row['tool_calls'], row['changes'], row['started'], row['ended']),
                         ('claude', 's1', None, ['model-a'], 2, 2, ['demo-change'],
                          '2026-12-01T10:00:00.000Z', '2026-12-01T10:06:00.000Z'))

    def test_subagents_are_rows_of_their_own_and_totals_reconcile_with_the_rows(self):
        self.claude_file('s1.jsonl', [self.assistant('m1', '2026-12-01T10:00:00.000Z', usage(1, 2, 3, 4))])
        self.claude_file('s1/subagents/agent-a1.jsonl',
                         [self.assistant('m9', '2026-12-01T10:01:00.000Z', usage(10, 20, 30, 40), agentId='a1')])
        self.codex_file('c1', self.root, [{'input_tokens': 500, 'cached_input_tokens': 400, 'output_tokens': 7,
                                           'reasoning_output_tokens': 2, 'total_tokens': 507}])
        report = self.run_cli('stats')
        self.assertEqual(sorted((row['client'], row['session'], row['agent'] or '') for row in report['sessions']),
                         [('claude', 's1', ''), ('claude', 's1', 'a1'), ('codex', 'c1', '')])
        for total in report['totals']:
            rows = [row for row in report['sessions'] if row['client'] == total['client']]
            self.assertEqual(total['sessions'], len(rows))
            for field in ('input', 'cached_input', 'output'):
                self.assertEqual(total['tokens'][field], sum(row['tokens'][field] for row in rows))
        self.assertEqual({total['client']: total['tokens']['input'] for total in report['totals']},
                         {'claude': 66, 'codex': 500})

    def test_codex_takes_the_running_total_and_does_not_add_the_cache_twice(self):
        self.change('demo-change')
        self.codex_file('c1', self.root, [
            {'input_tokens': 100, 'cached_input_tokens': 0, 'output_tokens': 5, 'reasoning_output_tokens': 1},
            None,
            {'input_tokens': 900, 'cached_input_tokens': 700, 'output_tokens': 40, 'reasoning_output_tokens': 9}],
            calls=['{"cmd": "sed -n 1,5p pcdd/changes/demo-change.md"}'])
        self.codex_file('c2', self.home / 'elsewhere', [{'input_tokens': 9999, 'output_tokens': 9999}])
        row, = self.run_cli('stats')['sessions']
        # The provider did not report cache writes: unknown, not zero.
        self.assertEqual(row['tokens'], {'input': 900, 'cached_input': 700, 'cache_write': None,
                                         'output': 40, 'reasoning': 9})
        self.assertEqual((row['session'], row['models'], row['tool_calls'], row['changes']),
                         ('c1', ['model-x'], 1, ['demo-change']))

    def test_a_session_without_counters_is_unknown_and_never_zero(self):
        self.claude_file('s1.jsonl', [self.assistant('m1', '2026-12-01T10:00:00.000Z', usage(0, 0, 0, 0),
                                                     model='<synthetic>')])
        self.codex_file('c1', self.root, [None])
        report = self.run_cli('stats')
        for row in report['sessions']:
            self.assertEqual(set(row['tokens'].values()), {None}, row)
        for total in report['totals']:
            self.assertEqual((total['sessions'], total['without_usage'], set(total['tokens'].values())),
                             (1, 1, {None}))
        self.assertIn('unknown', self.run_cli('stats', machine=False))

    def test_only_sessions_of_this_project_are_read(self):
        other = self.home / 'project-other'
        self.claude_file('s2.jsonl', [self.assistant('m1', '2026-12-01T10:00:00.000Z', usage(1, 1, 1, 1))], cwd=other)
        # A session started in a subfolder belongs to the project; a folder that only shares the name does not.
        self.claude_file('s3.jsonl', [self.assistant('m1', '2026-12-01T10:00:00.000Z', usage(1, 1, 1, 1))],
                         cwd=self.root / 'apps')
        self.claude_file('s4.jsonl', [self.assistant('m1', '2026-12-01T10:00:00.000Z', usage(1, 1, 1, 1))],
                         cwd=other, folder=str(self.root))
        self.assertEqual([row['session'] for row in self.run_cli('stats')['sessions']], ['s3'])

    def test_filters_by_change_and_by_date(self):
        def edit(name):
            return [{'type': 'tool_use', 'id': name, 'name': 'Edit', 'input': {'file_path': 'pcdd/changes/%s.md' % name}}]
        self.change('one', 'two')
        self.claude_file('s1.jsonl', [self.assistant('m1', '2026-11-30T23:00:00.000Z', usage(1, 1, 1, 1), edit('one'))])
        # The subagent never named the document, but its usage belongs to the session that did.
        self.claude_file('s1/subagents/agent-a1.jsonl',
                         [self.assistant('m8', '2026-11-30T23:01:00.000Z', usage(1, 1, 1, 1), agentId='a1')])
        self.claude_file('s2.jsonl', [self.assistant('m1', '2026-12-05T10:00:00.000Z', usage(1, 1, 1, 1), edit('two'))])
        self.assertEqual([(row['session'], row['agent']) for row in self.run_cli('stats', '--change', 'one')['sessions']],
                         [('s1', None), ('s1', 'a1')])
        self.assertEqual([row['session'] for row in self.run_cli('stats', '--since', '2026-12-01')['sessions']], ['s2'])
        for date in ('yesterday', '2026-13-45'):
            self.assertEqual(self.run_cli('stats', '--since', date, ok=False)['error']['code'], 'invalid_state')

    def test_a_response_copied_into_a_resumed_session_counts_once(self):
        first = self.assistant('m1', '2026-12-01T10:00:00.000Z', usage(10, 20, 30, 40),
                               [{'type': 'tool_use', 'id': 't1', 'name': 'Read', 'input': {}}])
        second = self.assistant('m2', '2026-12-01T10:01:00.000Z', usage(1, 2, 3, 4))
        self.claude_file('s1.jsonl', [first, second])
        # Resuming writes a new file that starts with the earlier responses.
        self.claude_file('s2.jsonl', [first, self.assistant('m3', '2026-12-02T09:00:00.000Z', usage(100, 0, 0, 5))])
        self.claude_file('s3.jsonl', [first, second])
        # A copy that keeps the session of its original is still that one session.
        self.claude_file('copy.jsonl', [first, second], session='s1')
        report = self.run_cli('stats')
        self.assertEqual([(row['session'], row['requests'], row['tool_calls'], row['tokens']['input'],
                           row['tokens']['output']) for row in report['sessions']],
                         [('s1', 2, 1, 66, 44), ('s2', 1, 0, 100, 5), ('s3', 0, 0, 0, 0)])
        self.assertEqual((report['totals'][0]['tokens']['input'], report['totals'][0]['without_usage']), (166, 0))

    def test_csv_has_one_row_per_session_and_leaves_unknown_values_empty(self):
        self.claude_file('s1.jsonl', [self.assistant('m1', '2026-12-01T10:00:00.000Z', usage(1, 2, 3, 4))])
        self.codex_file('c1', self.root, [None])
        rows = list(csv.DictReader(io.StringIO(self.run_cli('stats', '--csv', machine=False))))
        self.assertEqual([(row['client'], row['input'], row['output']) for row in rows],
                         [('claude', '6', '4'), ('codex', '', '')])

    def test_without_logs_it_reports_the_missing_sources_and_writes_nothing(self):
        before = sorted(str(path) for path in self.root.rglob('*'))
        report = self.run_cli('stats')
        self.assertEqual((report['sessions'], report['totals']), ([], []))
        self.assertEqual({source['client']: source['status'] for source in report['sources']},
                         {'claude': 'not_found', 'codex': 'not_found', 'antigravity': 'unsupported'})
        self.assertIn('No sessions', self.run_cli('stats', machine=False))
        self.assertEqual(before, sorted(str(path) for path in self.root.rglob('*')))


if __name__ == '__main__':
    unittest.main()
