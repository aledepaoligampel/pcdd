import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

CLI = Path(__file__).resolve().parents[1] / 'pcdd.py'
# Each run of the fake gate appends a line to a file outside the repository.
COUNT = '{python} -c "import os;open(os.environ[\'RUNS\'],\'a\').write(\'x\')"'


class ChecksTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name) / 'repo'
        self.root.mkdir()
        self.runs = Path(temp.name) / 'runs'
        self.count = COUNT.format(python=sys.executable)
        self.env = dict(os.environ, RUNS=str(self.runs), GIT_CONFIG_GLOBAL=os.devnull,
                        GIT_CONFIG_NOSYSTEM='1')
        self.env.pop('PCDD_GATE', None)
        self.git('init', '-q')
        self.run_cli('init')
        (self.root / 'app.txt').write_text('one')
        self.config(gate=[self.count])
        self.commit()

    def git(self, *args, cwd=None):
        return subprocess.run(['git', '-c', 'user.name=t', '-c', 'user.email=t@example.invalid', *args],
                              cwd=cwd or self.root, env=self.env, check=True, capture_output=True, text=True).stdout

    def commit(self):
        self.git('add', '-A')
        self.git('commit', '-qm', 'x', '--allow-empty')

    def config(self, **values):
        path = self.root / '.pcdd/config.json'
        path.write_text(json.dumps({'schema': 1, 'database_gate': [], **values}))

    def run_cli(self, *args, ok=True, **env):
        result = subprocess.run([sys.executable, str(CLI), '--json', '--project', str(self.root), *args],
                                capture_output=True, text=True, env=dict(self.env, **env))
        self.assertEqual(result.returncode == 0, ok, result.stdout + result.stderr)
        return json.loads(result.stdout)

    def gate(self, *args, **kwargs):
        return self.run_cli('gate', *args, **kwargs)['result']

    def count_runs(self):
        return len(self.runs.read_text()) if self.runs.exists() else 0

    def test_identical_inputs_run_once_and_changes_run_again(self):
        self.assertEqual([self.gate(), self.gate()], ['passed', 'reused'])
        self.assertEqual(self.count_runs(), 1)
        changes = (
            lambda: (self.root / 'app.txt').write_text('two'),
            lambda: (self.root / 'new.txt').write_text('untracked'),
            lambda: (self.root / 'app.txt').chmod(0o755),
            lambda: (self.root / 'app.txt').unlink(),
            lambda: self.config(gate=[self.count, self.count + ' ']),
        )
        for index, change in enumerate(changes):
            change()
            self.assertEqual([self.gate(), self.gate()], ['passed', 'reused'], index)
        self.assertEqual(self.gate('--force'), 'passed')

    def test_committing_verified_content_and_change_documents_keep_the_result(self):
        (self.root / 'app.txt').write_text('two')
        self.assertEqual(self.gate(), 'passed')
        self.run_cli('new', 'demo')
        self.commit()
        self.assertEqual(self.gate(), 'reused')
        # Recording or closing a pending review is not a change to verify either.
        (self.root / 'pcdd/reviews.md').write_text('- [!] medium, item 2: demo\n')
        self.assertEqual(self.gate(), 'reused')
        self.config(gate=[self.count], gate_ignore=[])
        self.assertEqual(self.gate(), 'passed')
        (self.root / 'pcdd/changes/demo.md').write_text('## Tasks\n')
        self.assertEqual(self.gate(), 'passed')

    def test_a_result_from_a_later_commit_does_not_cover_an_earlier_base(self):
        (self.root / 'app.txt').write_text('two')
        self.commit()
        self.assertEqual(self.gate(), 'passed')  # a gate by differences had nothing to test
        self.git('reset', '-q', '--soft', 'HEAD~1')
        self.assertEqual(self.gate(), 'passed')
        self.assertEqual(self.count_runs(), 2)

    def test_failures_and_inputs_changed_while_running_are_not_kept(self):
        self.config(gate=[self.count, 'exit 3', self.count])
        report = self.run_cli('gate', ok=False)
        self.assertEqual((report['result'], report['commands'][-1]['exit_code']), ('failed', 3))
        self.assertEqual(self.gate(ok=False), 'failed')
        self.assertEqual(self.count_runs(), 2)  # stops at the failure, never reuses it
        self.config(gate=[self.count, 'echo x >> app.txt'])
        report = self.run_cli('gate')
        self.assertEqual((report['result'], report['saved'], report['reason']),
                         ('passed', False, 'inputs_changed'))
        self.assertEqual(self.gate(), 'passed')

    def test_declared_inputs_outside_git_invalidate(self):
        (self.root / '.gitignore').write_text('.env\n')
        (self.root / '.env').write_text('A=1')
        self.config(gate=[self.count], gate_inputs={'files': ['.env'], 'env': ['MODE'], 'commands': ['cat .env']})
        self.assertEqual([self.gate(), self.gate()], ['passed', 'reused'])
        self.assertEqual(self.gate(MODE='ci'), 'passed')
        (self.root / '.env').write_text('A=2')
        self.assertEqual(self.gate(), 'passed')
        self.config(gate=[self.count], gate_inputs={'commands': ['exit 1']})
        self.assertIn('error', self.run_cli('gate', ok=False))

    def test_what_cannot_be_identified_always_runs(self):
        nested = self.root / 'nested'
        nested.mkdir()
        self.git('init', '-q', cwd=nested)
        (nested / 'a').write_text('a')
        self.git('add', 'a', cwd=nested)
        self.git('commit', '-qm', 'x', cwd=nested)
        self.assertEqual([self.gate(), self.gate()], ['passed', 'passed'])
        self.config(gate=[], database_gate=[self.count])
        self.assertEqual([self.gate('--database'), self.gate('--database')], ['passed', 'passed'])
        self.assertIn('error', self.run_cli('gate', ok=False))  # an empty gate is not a pass

    def test_without_git_it_runs_and_says_so(self):
        with tempfile.TemporaryDirectory() as plain:
            self.root = Path(plain)
            self.run_cli('init')
            self.config(gate=[self.count])
            report = self.run_cli('gate')
            self.assertEqual((report['result'], report['saved'], report['reason']),
                             ('passed', False, 'not_identifiable'))

    def test_command_output_stays_off_stdout_and_a_nested_gate_is_refused(self):
        self.config(gate=['echo visible'])
        result = subprocess.run([sys.executable, str(CLI), '--json', '--project', str(self.root), 'gate'],
                                capture_output=True, text=True, env=self.env)
        self.assertEqual(json.loads(result.stdout)['result'], 'passed')
        self.assertIn('visible', result.stderr)
        self.config(gate=[f'{sys.executable} {CLI} --project . gate'])
        self.assertEqual(self.gate(ok=False), 'failed')

    def test_risk_floor_follows_the_changed_paths(self):
        self.assertIsNone(self.run_cli('risk')['level'])
        rules = {'medium': ['docs/*.txt'], 'high': ['db/migrations/**', 'pay']}
        self.config(gate=[], risk=rules)
        for name in ('db/migrations/0001.sql', 'docs/a.txt', 'docs/deep/a.txt', 'pay/total.py', 'payments.py'):
            path = self.root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(name * 20)
        self.commit()
        self.assertEqual(self.run_cli('risk')['level'], 'low')
        (self.root / 'payments.py').write_text('x')
        (self.root / 'docs/deep/a.txt').write_text('x')
        self.assertEqual(self.run_cli('risk')['level'], 'low')
        (self.root / 'docs/a.txt').write_text('x')
        self.assertEqual(self.run_cli('risk')['level'], 'medium')
        (self.root / 'pay/total.py').rename(self.root / 'total.py')  # moved out: still touches the area
        report = self.run_cli('risk')
        self.assertEqual((report['level'], report['matches']['high']), ('high', ['pay/total.py']))
        self.commit()
        self.assertEqual(self.run_cli('risk')['level'], 'low')
        self.assertEqual(self.run_cli('risk', '--base', 'HEAD~1')['level'], 'high')
        self.assertIn('error', self.run_cli('risk', '--base', 'missing', ok=False))

    def test_a_change_cannot_lower_its_own_floor(self):
        self.config(gate=[], risk={'high': ['pay/**']})
        self.commit()
        (self.root / 'pay').mkdir()
        (self.root / 'pay/total.py').write_text('x')
        self.config(gate=[], risk={'high': []})
        report = self.run_cli('risk')
        self.assertEqual((report['level'], report['rules_changed']), ('high', True))

    def test_hooks_in_a_worktree_see_the_real_content(self):
        sub = self.root / 'sub'
        sub.mkdir()
        self.git('mv', '.pcdd', 'AGENTS.md', 'CLAUDE.md', '.agents', '.claude', 'sub')
        (self.root / 'shared.txt').write_text('ok')
        (sub / 'db').mkdir()
        (sub / 'db/a.sql').write_text('a')
        (sub / '.pcdd/config.json').write_text(json.dumps(
            {'schema': 1, 'gate': ['grep -q ok ../shared.txt'], 'risk': {'high': ['db/**']}}))
        self.commit()
        tree = self.root.parent / 'tree'
        self.git('worktree', 'add', '-q', str(tree))
        self.root = tree / 'sub'
        hook = {'GIT_DIR': self.git('rev-parse', '--absolute-git-dir', cwd=tree).strip()}
        self.assertEqual(self.gate(**hook), 'passed')
        (tree / 'shared.txt').write_text('bad')
        self.assertEqual(self.gate(ok=False, **hook), 'failed')
        self.assertEqual(self.run_cli('risk', **hook)['level'], 'low')
        (tree / 'sub/db/a.sql').unlink()
        self.assertEqual(self.run_cli('risk', **hook)['level'], 'high')

    def test_risk_sees_staged_content_hidden_by_the_files_on_disk(self):
        self.config(gate=[], risk={'high': [' ./db//**']})
        (self.root / 'db').mkdir()
        (self.root / 'db/a.sql').write_text('a')
        self.commit()
        (self.root / 'db/a.sql').write_text('b')
        self.git('add', '-A')
        (self.root / 'db/a.sql').write_text('a')
        self.assertEqual(self.run_cli('risk')['level'], 'high')
        self.config(gate=[], risk={'medium': ['./']})
        self.assertEqual(self.run_cli('risk')['level'], 'high')  # the base's rules still apply
        self.commit()
        (self.root / 'app.txt').write_text('two')
        self.assertEqual(self.run_cli('risk')['level'], 'medium')

    def test_links_are_followed_to_their_content(self):
        outside = self.root.parent / 'shared.env'
        outside.write_text('1')
        (self.root / 'link').symlink_to(outside)
        self.assertEqual([self.gate(), self.gate()], ['passed', 'reused'])
        outside.write_text('2')
        self.assertEqual(self.gate(), 'passed')
        (self.root / 'kept').mkdir()
        (self.root / 'kept/a').write_text('a')
        (self.root / 'folder').symlink_to('kept')
        (self.root / 'loop').symlink_to('loop')
        self.assertEqual([self.gate(), self.gate()], ['passed', 'reused'])
        (self.root / '.gitignore').write_text('kept/\n')  # its files are no longer listed
        self.assertEqual([self.gate(), self.gate()], ['passed', 'passed'])

    @unittest.skipIf(os.name == 'nt' or not hasattr(os, 'geteuid') or os.geteuid() == 0, 'needs permissions')
    def test_a_pass_survives_a_read_only_git_folder(self):
        folder = self.root / '.git'
        folder.chmod(0o555)
        self.addCleanup(folder.chmod, 0o755)
        report = self.run_cli('gate')
        self.assertEqual((report['result'], report['reason']), ('passed', 'not_writable'))

    def test_invalid_settings_are_rejected(self):
        for values in ({'gate': ['x'], 'gate_inputs': []}, {'gate': ['x'], 'gate_ignore': 'a'},
                       {'gate': [1]}, {'gate': [], 'risk': {'high': 'db'}}, {'gate': [], 'risk': {'huge': []}},
                       {'gate': [], 'risk': {'high': ['db/*.{sql,js}']}}, {'gate': [], 'risk': {'high': ['!db']}},
                       {'gate': ['x'], 'gate_inputs': {'files': ['.env*']}}):
            self.config(**values)
            self.assertIn('error', self.run_cli('doctor', ok=False), values)


if __name__ == '__main__':
    unittest.main()
