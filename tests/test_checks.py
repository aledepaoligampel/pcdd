import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile
import time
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

    def test_a_captured_gate_shows_only_the_end_of_a_failure_and_keeps_the_rest(self):
        noisy = f'{sys.executable} -c "for i in range(3000): print(\'line\', i)"'
        run = lambda *args, **env: subprocess.run(
            [sys.executable, str(CLI), *args, '--project', str(self.root), 'gate'], capture_output=True, text=True,
            env=dict({k: v for k, v in self.env.items() if k != 'CI'}, **env))
        self.config(gate=[noisy])
        result = run('--lang', 'en')
        self.assertEqual((result.returncode, len(result.stdout.splitlines())), (0, 2))
        # Where to look is said before anything runs: a gate that hangs may be killed without a word.
        self.assertEqual(len(result.stderr.splitlines()), 1)
        self.assertIn('pcdd-gate.log', result.stderr)
        self.assertIn('pcdd-gate.log', result.stdout)  # How many tests ran is one read away, not one more run.
        # What a command writes on both outputs is kept in order, and an earlier command is not mixed in.
        self.config(gate=['echo first', noisy + '; echo the reason >&2; exit 3'])
        result = run('--lang', 'en')
        shown = result.stdout.splitlines()
        self.assertEqual((result.returncode, len(result.stderr.splitlines())), (1, 1))
        self.assertLess(len(shown), 70)
        self.assertIn('the reason', shown)
        self.assertIn('line 2999', shown)
        self.assertNotIn('line 5', shown)
        result = run('--json')
        self.assertEqual(result.stderr, '')  # A program may read it with 2>&1.
        report = json.loads(result.stdout)
        self.assertEqual((report['result'], report['output'].splitlines()[-1]), ('failed', 'the reason'))
        log = Path(report['log'])
        self.assertIn(str(log), run('--lang', 'en').stdout)
        self.assertEqual([word in log.read_text().splitlines() for word in ('first', 'line 0', 'the reason')], [True] * 3)
        # The log neither changes the content that the gate identifies nor piles up.
        self.assertEqual(self.git('status', '--porcelain'), ' M .pcdd/config.json\n')
        self.assertEqual(len(list((self.root / '.git').glob('pcdd-gate*.log'))), 1)
        # One endless line is cut too.
        self.config(gate=[f'{sys.executable} -c "print(\'x\' * 10**6)"; exit 1'])
        self.assertLess(len(run('--lang', 'en').stdout), 10000)
        # The log of a CI job is read later, on a machine that is gone: everything goes there.
        self.config(gate=[noisy + ' '])
        self.assertIn('line 5', run('--lang', 'en', CI='true').stdout.splitlines())

    def test_a_failure_is_shown_even_where_the_git_folder_cannot_be_written(self):
        plain = self.root.parent / 'plain'
        plain.mkdir()
        subprocess.run([sys.executable, str(CLI), '--json', '--project', str(plain), 'init'], env=self.env,
                       capture_output=True, check=True)
        (plain / '.pcdd/config.json').write_text(json.dumps({'schema': 1, 'gate': ['echo why; exit 1']}))
        result = subprocess.run([sys.executable, str(CLI), '--json', '--project', str(plain), 'gate'],
                                env=dict(self.env, CI=''), capture_output=True, text=True)
        report = json.loads(result.stdout)
        self.assertEqual((report['result'], report['output']), ('failed', 'why'))
        self.addCleanup(lambda: Path(report['log']).unlink())
        self.assertIn('why', Path(report['log']).read_text())
        self.assertNotIn(str(plain), report['log'])

    def test_the_end_of_a_failure_survives_progress_lines_and_a_reopened_stderr(self):
        script = self.root.parent / 'noisy.py'
        script.write_text('import sys\nprint("REASON")\nfor i in range(20000): sys.stdout.write("\\rprogress %d" % i)\nsys.exit(1)\n')
        self.config(gate=[f'{sys.executable} {script}'])
        self.assertEqual(self.run_cli('gate', ok=False, CI='')['output'].split(), ['REASON', 'progress', '19999'])
        # Writing to a file by this name empties it on Linux: nothing before it may be lost.
        self.config(gate=['echo first', 'echo early; echo x > /dev/stderr; echo late > /dev/stderr; exit 1'])
        report = self.run_cli('gate', ok=False, CI='')
        self.assertEqual(report['output'].splitlines(), ['early', 'x', 'late'])
        self.assertIn('first', Path(report['log']).read_text())

    def test_a_server_that_one_command_leaves_running_serves_the_next_and_holds_nothing(self):
        alive = self.root.parent / 'alive'
        server = self.root.parent / 'server.py'
        server.write_text('import os, pathlib, sys, time\nfor i in range(1500):\n    print("server", i, flush=True)\n'
                          '    pathlib.Path(sys.argv[1] + ".new").write_text(str(i))\n'
                          '    os.replace(sys.argv[1] + ".new", sys.argv[1])  # never seen empty\n    time.sleep(0.01)\n')
        start = f'{sys.executable} {server} {alive} &'
        self.config(gate=[start, f'sleep 1; a=$(cat {alive}); sleep 0.5; test "$(cat {alive})" -gt "$a"'])
        started = time.monotonic()
        self.assertEqual(self.gate('--force', CI=''), 'passed')
        # What it writes after the command ended does not push out the reason.
        self.config(gate=[start + ' echo the reason; exit 1'])
        self.assertIn('the reason', self.run_cli('gate', ok=False, CI='')['output'].splitlines())
        self.assertLess(time.monotonic() - started, 14)

    @unittest.skipIf(os.name == 'nt', 'needs a pipe that does not block')
    def test_a_process_that_floods_the_output_without_blocking_does_not_break_the_gate(self):
        flood = self.root.parent / 'flood.py'
        flood.write_text('import os, time\nos.set_blocking(1, False)\nend = time.time() + 1.5\n'
                         'while time.time() < end:\n    try: os.write(1, b"x\\n" * 4096)\n    except BlockingIOError: pass\n')
        self.config(gate=[f'{sys.executable} {flood} &', *['sleep 0.1'] * 5, 'exit 3'])
        self.assertEqual(self.run_cli('gate', ok=False, CI='')['commands'][-1]['exit_code'], 3)

    @unittest.skipIf(os.name == 'nt', 'needs a pipe that does not block')
    def test_a_command_that_leaves_the_output_non_blocking_does_not_break_the_next(self):
        self.config(gate=[f'{sys.executable} -c "import os; os.set_blocking(1, False)"',
                          f'{sys.executable} -c "import os; print(os.get_blocking(1)); exit(3)"'])
        self.assertEqual(self.run_cli('gate', ok=False, CI='')['output'], 'True')

    @unittest.skipIf(os.name == 'nt', 'needs a POSIX shell')
    def test_what_a_helper_writes_just_after_the_command_ended_is_kept(self):
        self.config(gate=['(sleep 0.3; echo REASON) & exit 1'])
        report = self.run_cli('gate', ok=False, CI='')
        self.assertEqual(report['output'], 'REASON')
        self.assertIn('REASON', Path(report['log']).read_text().splitlines())
        # A server that says goodbye at length does not push the reason out.
        self.config(gate=['echo REASON; (sleep 0.2; seq 1 500) & exit 1'])
        shown = self.run_cli('gate', ok=False, CI='')['output'].splitlines()
        self.assertEqual((shown[0], shown[-1], len(shown)), ('REASON', '500', 60))

    @unittest.skipIf(os.name == 'nt', 'needs POSIX signals')
    def test_an_interrupted_gate_keeps_the_log_it_announced(self):
        plain = self.root.parent / 'plain'
        plain.mkdir()
        subprocess.run([sys.executable, str(CLI), '--json', '--project', str(plain), 'init'], env=self.env,
                       capture_output=True, check=True)
        (plain / '.pcdd/config.json').write_text(json.dumps({'schema': 1, 'gate': ['echo EVIDENCE; exec sleep 20']}))
        with subprocess.Popen([sys.executable, str(CLI), '--lang', 'en', '--project', str(plain), 'gate'], text=True,
                              env=dict(self.env, CI=''), stdout=subprocess.PIPE, stderr=subprocess.PIPE) as process:
            self.addCleanup(process.kill)
            log = Path(process.stderr.readline().strip().partition(': ')[2])
            self.addCleanup(lambda: log.exists() and log.unlink())
            end = time.monotonic() + 10
            while 'EVIDENCE\n' not in log.read_text() and time.monotonic() < end:
                time.sleep(0.05)
            process.send_signal(signal.SIGINT)
            process.communicate(timeout=10)
        self.assertIn('EVIDENCE', log.read_text().splitlines())

    @unittest.skipIf(os.name == 'nt', 'needs a POSIX pipe')
    def test_a_closed_stderr_does_not_stop_the_gate(self):
        self.config(gate=['echo why; exit 1'])
        source, target = os.pipe()
        os.close(source)
        try:
            result = subprocess.run([sys.executable, str(CLI), '--lang', 'en', '--project', str(self.root), 'gate'],
                                    stdout=subprocess.PIPE, stderr=target, text=True, env=dict(self.env, CI=''))
        finally:
            os.close(target)
        self.assertEqual((result.returncode, result.stdout.splitlines()[0]), (1, 'why'))

    @unittest.skipIf(os.name == 'nt', 'needs a POSIX shell')
    def test_a_captured_command_that_asks_gets_no_answer_instead_of_waiting(self):
        self.config(gate=['printf "Continue? "; read a || exit 4'])
        with subprocess.Popen([sys.executable, str(CLI), '--json', '--project', str(self.root), 'gate'], text=True,
                              env=dict(self.env, CI=''), stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                              stderr=subprocess.DEVNULL) as process:
            self.addCleanup(process.kill)
            try:
                process.wait(20)
            except subprocess.TimeoutExpired:
                process.stdin.close()
                self.fail('The gate waits for an answer')
            report = json.loads(process.stdout.read())
        self.assertEqual((report['commands'][0]['exit_code'], report['output']), (4, 'Continue? '))

    def test_where_an_open_log_cannot_be_renamed_only_the_last_one_is_left(self):
        # As on Windows, where the first attempt, with the file open, always fails.
        code = ('import os, sys; sys.path.insert(0, sys.argv.pop(1)); real, tried = os.replace, []\n'
                'def replace(source, target):\n'
                '    if str(target).endswith(".log") and not tried:\n'
                '        tried.append(1); raise PermissionError(source)\n'
                '    real(source, target)\n'
                'os.replace = replace\nfrom pcdd_toolkit.cli import main; main()')
        for command in ('echo one; exit 1', 'echo two; exit 1', 'echo three'):
            self.config(gate=[command])
            result = subprocess.run([sys.executable, '-c', code, str(CLI.parent / 'src'), '--json', '--project',
                                     str(self.root), 'gate'], capture_output=True, text=True, env=dict(self.env, CI=''))
            log = Path(json.loads(result.stdout)['log'])
            self.assertEqual([path.name for path in (self.root / '.git').glob('pcdd-gate*.log')], [log.name])
            self.assertEqual(log.name, 'pcdd-gate.log')
            self.assertIn(command.split(';')[0].split()[1], log.read_text())

    @unittest.skipIf(os.name == 'nt', 'needs a shell that limits the size of files')
    def test_a_log_that_cannot_grow_does_not_hold_the_gate(self):
        self.config(gate=[f'{sys.executable} -c "for i in range(300000): print(\'line\', i)"; echo why; exit 1'])
        command = f'ulimit -f 200; exec "{sys.executable}" "{CLI}" --json --project "{self.root}" gate'
        result = subprocess.run(command, shell=True, env=dict(self.env, CI=''), capture_output=True, text=True, timeout=60)
        report = json.loads(result.stdout)
        self.assertEqual((report['output'].splitlines()[-1], report['log'], result.stderr), ('why', None, ''))

    def test_the_log_named_is_the_one_of_this_run(self):
        other = f'CI= {sys.executable} {CLI} --json --project . gate'
        nested = f'env -u PCDD_GATE {other}'
        flag = self.root.parent / 'inner'
        self.config(gate=[f'test -e {flag} && exit 0; touch {flag}; {nested} >/dev/null; echo outer; exit 1'])
        report = self.run_cli('gate', ok=False, CI='')
        # Another gate that started later took the place of this one's log.
        self.assertEqual((report['output'].splitlines()[-1], report['log']), ('outer', None))

    @unittest.skipIf(os.name == 'nt' or (hasattr(os, 'geteuid') and os.geteuid() == 0), 'needs folder permissions')
    def test_without_a_place_for_the_log_the_gate_still_runs(self):
        locked = self.root.parent / 'locked'
        locked.mkdir()
        self.config(gate=['echo why; exit 1'])
        code = ('import sys, tempfile; tempfile.tempdir = sys.argv.pop(1); sys.path.insert(0, sys.argv.pop(1)); '
                'from pcdd_toolkit.cli import main; main()')
        for folder in (self.root / '.git', locked):
            folder.chmod(0o555)
            self.addCleanup(folder.chmod, 0o755)
        # The temporary folder may also be the project itself, when Python finds no other.
        for place in (locked, self.root):
            result = subprocess.run([sys.executable, '-c', code, str(place), str(CLI.parent / 'src'), '--lang', 'en',
                                     '--project', str(self.root), 'gate'], cwd=self.root, capture_output=True, text=True,
                                    env=dict(self.env, CI=''))
            self.assertEqual((result.returncode, result.stdout.splitlines()[0]), (1, 'why'), result.stderr)
            self.assertEqual(list(self.root.glob('pcdd-gate*')), [])

    def test_command_output_stays_off_stdout_and_a_nested_gate_is_refused(self):
        self.config(gate=['echo visible'])
        result = subprocess.run([sys.executable, str(CLI), '--json', '--project', str(self.root), 'gate'],
                                capture_output=True, text=True, env=dict(self.env, CI='true'))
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
