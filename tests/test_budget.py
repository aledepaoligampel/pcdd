import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

CLI = Path(__file__).resolve().parents[1] / 'pcdd.py'
TESTS = {'files': ['tests/**'], 'max_ratio': 1.0, 'free_lines': 2}


def lines(count, word='line'):
    return ''.join(f'{word} {number}\n\n' for number in range(count))  # Blank lines do not count.


class BudgetTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name) / 'repo'
        self.root.mkdir()
        self.runs = Path(temp.name) / 'runs'
        self.env = dict(os.environ, RUNS=str(self.runs), GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_NOSYSTEM='1')
        self.env.pop('PCDD_GATE', None)
        self.git('init', '-q')
        self.run_cli('init')
        self.put('app.py', lines(3, 'old'))
        self.put('tests/test_app.py', lines(4, 'check'))
        self.config(tests=TESTS)
        self.commit()

    def git(self, *args):
        return subprocess.run(['git', '-c', 'user.name=t', '-c', 'user.email=t@example.invalid', *args],
                              cwd=self.root, env=self.env, check=True, capture_output=True, text=True).stdout

    def commit(self):
        self.git('add', '-A')
        self.git('commit', '-qm', 'x', '--allow-empty')

    def put(self, name, text):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)

    def config(self, **values):
        gate = f'{sys.executable} -c "import os;open(os.environ[\'RUNS\'],\'a\').write(\'x\')"'
        self.put('.pcdd/config.json', json.dumps({'schema': 1, 'gate': [gate], 'database_gate': [], **values}))

    def run_cli(self, *args, ok=True, machine=True):
        result = subprocess.run([sys.executable, str(CLI), *(['--json'] if machine else ['--lang', 'en']),
                                 '--project', str(self.root), *args], capture_output=True, text=True, env=self.env)
        self.assertEqual(result.returncode == 0, ok, result.stdout + result.stderr)
        return json.loads(result.stdout) if machine else result.stdout + result.stderr

    def measured(self):
        report = self.run_cli('tests')
        return report['state'], report['test_lines'], report['code_lines'], report['limit']

    def test_only_code_and_tests_that_are_not_committed_count(self):
        self.assertEqual(self.measured(), ('within', 0, 0, 2))
        self.put('app.py', lines(3, 'old') + lines(5, 'new'))
        self.put('tests/test_new.py', lines(7))
        self.assertEqual(self.measured(), ('within', 7, 5, 7))
        # Documents, data, lockfiles, binaries and the kit do not make room for more tests, nor use it.
        self.put('README.md', lines(50))
        self.put('data.json', lines(50))
        self.put('yarn.lock', lines(50))
        self.put('tests/fixture.csv', lines(50))
        self.put('tests/__snapshots__/x.ambr', lines(50))
        for name in ('gradle.lockfile', 'Package.resolved', '.terraform.lock.hcl', 'notebook.ipynb'):
            self.put(name, lines(50))
        self.put('.pcdd/note.py', lines(50))
        (self.root / 'image.bin').write_bytes(b'\0\n' * 50)
        self.assertEqual(self.measured(), ('within', 7, 5, 7))
        self.git('add', '-A')
        self.assertEqual(self.measured(), ('within', 7, 5, 7))
        self.commit()
        self.assertEqual(self.measured(), ('within', 0, 0, 2))

    def test_moving_or_merging_tests_is_free_and_moving_code_makes_no_room(self):
        self.put('tests/test_moved.py', (self.root / 'tests/test_app.py').read_text())
        (self.root / 'tests/test_app.py').unlink()
        self.put('moved.py', (self.root / 'app.py').read_text())
        (self.root / 'app.py').unlink()
        self.assertEqual(self.measured(), ('within', 0, 0, 2))
        self.put('tests/test_moved.py', lines(1))
        self.assertEqual(self.measured()[1], -3)
        self.git('checkout', '-q', '.')
        (self.root / 'tests/test_moved.py').unlink()
        (self.root / 'moved.py').unlink()
        # Where the disk ignores case, both names open the same file.
        self.git('mv', 'app.py', 'App.py')
        self.git('mv', 'tests/test_app.py', 'tests/Test_app.py')
        self.assertEqual(self.measured(), ('within', 0, 0, 2))
        if (self.root / 'APP.py').exists():  # The same rename, before Git is told about it.
            self.git('rm', '-q', '--cached', 'App.py', 'tests/Test_app.py')
            self.assertEqual(self.measured(), ('within', 0, 0, 2))
        self.git('config', 'core.ignorecase', 'true')
        self.config(tests=dict(TESTS, files=['Tests/**']))
        self.commit()
        self.put('tests/new.py', lines(5))
        self.assertEqual(self.measured()[:3], ('over', 5, 0))

    def test_the_gate_stops_before_its_commands_even_with_a_saved_result(self):
        self.put('tests/test_app.py', lines(6, 'check'))
        self.assertEqual(self.run_cli('gate')['result'], 'passed')
        self.put('tests/test_app.py', lines(7, 'check'))
        report = self.run_cli('gate', ok=False)
        self.assertEqual((report['result'], report['reason'], report['commands']), ('failed', 'tests', []))
        self.assertEqual(report['tests']['files'], [{'path': 'tests/test_app.py', 'lines': 3}])
        self.assertEqual(self.run_cli('gate', '--force', ok=False)['reason'], 'tests')
        self.assertEqual(self.runs.read_text(), 'x')
        text = self.run_cli('gate', ok=False, machine=False)
        self.assertIn('tests/test_app.py', text)
        self.assertIn('--allow', text)
        # The content passed without a limit; the saved result does not hide that it is over it now.
        self.git('checkout', '-q', '.')
        self.config()
        self.commit()
        self.put('tests/test_app.py', lines(7, 'check'))
        self.assertEqual(self.run_cli('gate')['result'], 'passed')
        self.assertEqual(self.run_cli('gate')['result'], 'reused')

    def test_an_exception_covers_what_was_measured_until_the_commit(self):
        self.assertIn('error', self.run_cli('tests', '--allow', 'nothing to allow', ok=False))
        self.put('tests/test_app.py', lines(8, 'check'))
        self.assertIn('error', self.run_cli('tests', '--allow', '  ', ok=False))
        report = self.run_cli('tests', '--allow', 'the user accepted it')
        self.assertEqual((report['state'], report['note']), ('allowed', 'the user accepted it'))
        self.assertEqual(self.run_cli('gate')['tests']['note'], 'the user accepted it')
        self.assertEqual(self.run_cli('gate')['result'], 'reused')
        self.assertIn('the user accepted it', self.run_cli('gate', machine=False))
        self.put('tests/test_app.py', lines(9, 'check'))
        self.assertEqual(self.run_cli('gate', ok=False)['reason'], 'tests')
        self.put('tests/test_app.py', lines(8, 'check'))
        self.commit()
        self.put('tests/test_app.py', lines(12, 'check'))
        self.assertEqual(self.measured()[0], 'over')
        # A change that removes the limit still says why it passed, also when the result is reused.
        self.config()
        self.run_cli('tests', '--allow', 'still needed')
        self.assertEqual([self.run_cli('gate')['tests']['note'] for _ in range(2)], ['still needed'] * 2)
        # With two settings in force, code added later does not cancel it, whichever becomes the tighter one.
        self.config(tests={'files': ['tests/**', 'e2e/**'], 'max_ratio': 0, 'free_lines': 5})
        self.put('tests/test_app.py', lines(13, 'check'))
        self.put('e2e/flow.py', lines(1))
        self.run_cli('tests', '--allow', 'both')
        self.assertEqual(self.measured()[:2], ('allowed', 5))
        self.put('app.py', lines(3, 'old') + lines(30, 'new'))
        self.assertEqual(self.measured()[:2], ('allowed', 6))
        self.put('app.py', lines(3, 'old'))
        self.put('tests/test_app.py', lines(14, 'check'))  # Each setting allows the figure it measured, not the other's.
        self.assertEqual(self.measured()[:2], ('over', 6))

    def test_a_change_cannot_loosen_its_own_limit(self):
        self.put('tests/test_app.py', lines(7, 'check'))
        for loose in ({'files': ['tests/**'], 'free_lines': 500}, {'files': ['other/**']}, None):
            self.config(**({'tests': loose} if loose else {}))
            self.assertEqual(self.measured(), ('over', 3, 0, 2), loose)
            self.assertEqual(self.run_cli('gate', ok=False)['reason'], 'tests')
        self.config(tests=TESTS, gate_ignore=['tests/**'])
        self.assertEqual(self.measured()[0], 'over')
        # Neither by counting as tests the code it deletes, nor by no longer ignoring what it generated.
        (self.root / 'app.py').unlink()
        self.config(tests=dict(TESTS, files=['tests/**', 'app.py']))
        self.assertEqual(self.measured()[0], 'over')
        self.git('checkout', '-q', '.')
        self.config(tests=TESTS, gate_ignore=['gen/**'])
        self.commit()
        self.put('gen/code.py', lines(50))
        self.put('tests/test_app.py', lines(7, 'check'))
        self.config(tests=TESTS)
        self.assertEqual(self.measured()[0], 'over')
        # Nor by going back to a result saved before the limit was committed.
        self.git('checkout', '-q', '.')
        self.config()
        self.commit()
        self.put('tests/test_app.py', lines(20, 'check'))
        self.assertEqual(self.run_cli('gate')['result'], 'passed')
        self.config(tests=TESTS)
        self.git('add', '.pcdd/config.json')
        self.git('commit', '-qm', 'limit')
        self.config()
        self.assertEqual(self.run_cli('gate', ok=False)['reason'], 'tests')
        self.git('checkout', '-q', '.')
        (self.root / 'gen/code.py').unlink()
        self.config(tests={'files': ['tests/**'], 'free_lines': 0, 'max_ratio': 0.29})
        self.put('app.py', lines(3, 'old') + lines(100, 'new'))
        self.put('tests/test_app.py', self.git('show', 'HEAD:tests/test_app.py') + lines(29))
        self.assertEqual(self.measured(), ('within', 29, 100, 29))

    def test_without_a_limit_a_commit_or_git_nothing_is_measured(self):
        self.config()
        self.commit()
        self.put('tests/test_app.py', lines(500))
        self.assertEqual(self.run_cli('tests')['state'], 'none')
        self.assertNotIn('tests', self.run_cli('gate'))
        # The defaults apply to what the project does not set.
        self.config(tests={'files': ['tests/**']})
        self.assertEqual(self.measured()[3], 100)
        self.git('update-ref', '-d', 'HEAD')
        self.assertEqual(self.run_cli('tests')['state'], 'none')

    def test_a_merge_does_not_answer_for_the_other_branch(self):
        self.git('checkout', '-qb', 'other')
        self.put('tests/test_other.py', lines(50))
        self.commit()
        self.git('checkout', '-q', '-')
        self.git('merge', '-q', '--no-commit', '--no-ff', 'other')
        self.assertEqual(self.run_cli('tests')['state'], 'none')

    def test_a_project_in_a_subfolder_measures_only_itself(self):
        self.put('outside.py', lines(40))
        folder = self.root / 'sub'
        folder.mkdir()
        self.root, top = folder, self.root
        self.run_cli('init')
        self.put('tests/test_a.py', lines(2))
        self.config(tests=TESTS)
        self.root = top
        self.commit()
        self.put('outside.py', lines(90))
        self.root = folder
        self.put('tests/test_a.py', lines(6))
        self.assertEqual(self.measured(), ('over', 4, 0, 2))

    def test_invalid_settings_are_rejected(self):
        for value in ([], {}, {'files': []}, {'files': ['{a,b}']}, {'files': ['t'], 'max_ratio': -1},
                      {'files': ['t'], 'max_ratio': True}, {'files': ['t'], 'max_ratio': 1e308},
                      {'files': ['t'], 'free_lines': 1.5}, {'files': ['t'], 'other': 1}):
            self.config(tests=value)
            self.assertIn('error', self.run_cli('tests', ok=False), value)


if __name__ == '__main__':
    unittest.main()
