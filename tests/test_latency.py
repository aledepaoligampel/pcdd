import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

CLI = Path(__file__).resolve().parents[1] / 'pcdd.py'


class LatencyTests(unittest.TestCase):
    """What makes a command slow is starting Git: each read-only command asks it each thing once."""

    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        base = Path(temp.name).resolve()
        self.root = base / 'project'
        self.root.mkdir()
        self.log = base / 'git.log'
        shim = base / 'bin'
        shim.mkdir()
        (shim / 'git').write_text('#!/bin/sh\necho "$*" >> "%s"\nexec "%s" "$@"\n' % (self.log, shutil.which('git')))
        (shim / 'git').chmod(0o755)
        self.env = dict(os.environ, XDG_CONFIG_HOME=str(base / 'config'), PATH=str(shim) + os.pathsep + os.environ['PATH'])
        self.env.pop('PCDD_GATE', None)  # This suite may itself run inside a gate.
        self.git('init', '-q')
        self.run_cli('init')
        (self.root / '.pcdd/config.json').write_text(json.dumps(
            {'schema': 1, 'gate': ['true'], 'database_gate': [], 'risk': {'medium': ['src/**']}}))
        (self.root / 'src').mkdir()
        (self.root / 'src/app.txt').write_text('one')
        self.git('add', '-A')
        self.git('commit', '-qm', 'work')
        (self.root / 'src/app.txt').write_text('two')
        (self.root / 'new.txt').write_text('new')

    def git(self, *args):
        subprocess.run(['git', '-C', str(self.root), '-c', 'user.name=t', '-c', 'user.email=t@example.org', *args],
                       check=True, capture_output=True, env=self.env)

    def run_cli(self, *args):
        result = subprocess.run([sys.executable, str(CLI), '--json', '--project', str(self.root), *args],
                                env=self.env, capture_output=True, text=True)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        return json.loads(result.stdout)

    def calls(self, *args):
        self.log.write_text('')
        report = self.run_cli(*args)
        return report, self.log.read_text().splitlines()

    def test_status_never_starts_git(self):
        self.assertEqual(self.calls('status')[1], [])

    def test_a_reused_gate_asks_git_three_things(self):
        self.assertEqual(self.run_cli('gate')['result'], 'passed')
        report, calls = self.calls('gate')
        self.assertEqual(report['result'], 'reused')
        self.assertLessEqual(len(calls), 3, calls)

    def test_risk_with_its_review_state_asks_git_each_thing_once(self):
        report, calls = self.calls('risk')
        self.assertEqual((report['level'], report['review']['state'], report['review_due']), ('medium', 'none', True))
        self.assertEqual(len(calls), len(set(calls)), calls)
        self.assertLessEqual(len(calls), 8, calls)
        report, calls = self.calls('review')
        self.assertEqual(report['state'], 'none')
        self.assertLessEqual(len(calls), 6, calls)


if __name__ == '__main__':
    unittest.main()
