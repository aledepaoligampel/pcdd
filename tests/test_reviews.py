import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

CLI = Path(__file__).resolve().parents[1] / 'pcdd.py'


class ReviewTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve() / 'project'
        self.root.mkdir()
        self.env = dict(os.environ, XDG_CONFIG_HOME=str(Path(temp.name) / 'config'))
        self.git('init', '-q')
        self.run_cli('init')
        (self.root / 'app.txt').write_text('one')
        self.commit()

    def git(self, *args):
        subprocess.run(['git', '-C', str(self.root), '-c', 'user.name=t', '-c', 'user.email=t@example.org', *args],
                       check=True, capture_output=True)

    def commit(self):
        self.git('add', '-A')
        self.git('commit', '-qm', 'work')

    def run_cli(self, *args, ok=True, machine=True):
        command = [sys.executable, str(CLI)] + (['--json'] if machine else ['--lang', 'en'])
        result = subprocess.run(command + ['--project', str(self.root), *args], env=self.env,
                                capture_output=True, text=True)
        self.assertEqual(result.returncode == 0, ok, result.stdout + result.stderr)
        return json.loads(result.stdout) if machine else result.stdout

    def state(self):
        report = self.run_cli('review')
        return report['state'], report['stale']

    def test_a_review_covers_exactly_the_content_it_saw(self):
        self.assertEqual(self.state(), ('clean', []))
        self.assertEqual(self.run_cli('review', '--pass', 'nothing', ok=False)['error']['code'], 'conflict')
        (self.root / 'app.txt').write_text('two')
        (self.root / 'new.txt').write_text('new')
        self.assertEqual(self.state(), ('none', []))
        report = self.run_cli('review', '--pass', 'one reviewer, two defects fixed')
        self.assertEqual((report['state'], report['files']), ('passed', 2))
        self.assertEqual(self.state(), ('passed', []))
        # Edited after the review: the receipt no longer covers what would be committed.
        (self.root / 'app.txt').write_text('three')
        self.assertEqual(self.state(), ('stale', ['app.txt']))
        (self.root / 'other.txt').write_text('later')
        self.assertEqual(self.state(), ('stale', ['app.txt', 'other.txt']))
        (self.root / 'other.txt').unlink()
        (self.root / 'app.txt').write_text('two')
        self.assertEqual(self.state(), ('passed', []))
        (self.root / 'new.txt').unlink()
        self.assertEqual(self.state(), ('stale', ['new.txt']))
        (self.root / 'new.txt').write_text('new')
        # Committing the reviewed content leaves nothing to review; a later change starts over.
        self.commit()
        self.assertEqual(self.state(), ('clean', []))
        (self.root / 'app.txt').write_text('four')
        self.assertEqual(self.state(), ('none', []))
        self.assertIn('not reviewed', self.run_cli('review', machine=False))

    def test_the_review_is_written_down_and_closes_its_change(self):
        (self.root / 'pcdd/changes').mkdir(parents=True)
        document = self.root / 'pcdd/changes/roles.md'
        document.write_text('# roles\n\nRisk: high, item 2\n\n## Tasks\n- [x] T1 (S1) Done\n')
        (self.root / 'pcdd/reviews.md').write_text('- [!] medium, item 3: an older one, still pending')
        (self.root / 'app.txt').write_text('two')
        self.assertEqual(self.run_cli('status')['unreviewed'], [{'change': 'roles', 'risk': 'high'}])
        self.run_cli('review', '--pass', 'two reviewers; nothing to fix', '--change', 'roles')
        lines = (self.root / 'pcdd/reviews.md').read_text().splitlines()
        self.assertEqual(lines[0], '- [!] medium, item 3: an older one, still pending')
        self.assertRegex(lines[1], r'^- \[x\] \d{4}-\d\d-\d\d Review: PASS, two reviewers; nothing to fix '
                                   r'\(change roles; 1 file; [0-9a-f]{8}\)$')
        status = self.run_cli('status')
        self.assertEqual((status['unreviewed'], status['reviews']), ([], ['medium, item 3: an older one, still pending']))
        # The documents of the change and the ledger are not the reviewed content.
        document.write_text(document.read_text() + '\n## Evidence\nMore notes.\n')
        self.assertEqual(self.state(), ('passed', []))
        self.assertEqual(self.run_cli('review', '--pass', 'x', '--change', 'Not A Name', ok=False)['error']['code'], 'conflict')

    def test_the_risk_floor_says_when_a_review_is_due(self):
        self.assertIsNone(self.run_cli('risk')['review_due'])
        (self.root / '.pcdd/config.json').write_text(json.dumps(
            {'schema': 1, 'gate': [], 'database_gate': [], 'risk': {'medium': ['app.txt']}}))
        self.commit()
        (self.root / 'notes.txt').write_text('low')
        self.assertEqual((self.run_cli('risk')['level'], self.run_cli('risk')['review_due']), ('low', False))
        (self.root / 'app.txt').write_text('two')
        report = self.run_cli('risk')
        self.assertEqual((report['level'], report['review_due'], report['review']['state']), ('medium', True, 'none'))
        self.run_cli('review', '--pass', 'one reviewer')
        self.assertFalse(self.run_cli('risk')['review_due'])
        (self.root / 'app.txt').write_text('three')
        report = self.run_cli('risk')
        self.assertEqual((report['review_due'], report['review']['state']), (True, 'stale'))
        self.assertIn('app.txt', self.run_cli('risk', machine=False))

    def test_what_is_staged_must_be_what_the_review_saw(self):
        (self.root / 'app.txt').write_text('bug')
        self.git('add', 'app.txt')
        (self.root / 'app.txt').write_text('fixed')
        # A commit would take the staged version, which is not the one on disk that was reviewed.
        self.assertEqual(self.run_cli('review', '--pass', 'rev', ok=False)['error']['code'], 'conflict')
        self.git('add', 'app.txt')
        self.run_cli('review', '--pass', 'rev')
        self.assertEqual(self.state(), ('passed', []))
        (self.root / 'app.txt').write_text('other')
        self.git('add', 'app.txt')
        (self.root / 'app.txt').write_text('fixed')
        self.assertEqual(self.state(), ('stale', ['app.txt']))
        # A staged deletion of a file the review saw edited is not what was reviewed either.
        self.git('add', 'app.txt')
        self.run_cli('review', '--pass', 'rev')
        self.git('rm', '-q', '--cached', 'app.txt')
        self.assertEqual(self.state(), ('stale', ['app.txt']))

    def test_a_receipt_belongs_to_its_project_and_survives_odd_files(self):
        other = self.root / 'other'
        other.mkdir()
        subprocess.run([sys.executable, str(CLI), '--json', '--project', str(other), 'init'], env=self.env,
                       capture_output=True, check=True)
        (other / 'app.txt').write_text('theirs')
        self.commit()
        (self.root / 'app.txt').write_text('mine')
        (other / 'app.txt').write_text('theirs, edited')
        # A nested repository is someone else's content: it is named, and the rest is still compared.
        (self.root / 'vendor').mkdir()
        subprocess.run(['git', '-C', str(self.root / 'vendor'), 'init', '-q'], check=True, capture_output=True)
        (self.root / 'vendor/lib.txt').write_text('x')
        subprocess.run(['git', '-C', str(self.root / 'vendor'), '-c', 'user.name=t', '-c', 'user.email=t@example.org',
                        'add', '-A'], check=True, capture_output=True)
        subprocess.run(['git', '-C', str(self.root / 'vendor'), '-c', 'user.name=t', '-c', 'user.email=t@example.org',
                        'commit', '-qm', 'v'], check=True, capture_output=True)
        report = self.run_cli('review', '--pass', 'rev')
        self.assertEqual((report['state'], report['unidentified']), ('passed', ['vendor/']))
        # Another project in the same repository has its own work, never reviewed.
        result = subprocess.run([sys.executable, str(CLI), '--json', '--project', str(other), 'review'], env=self.env,
                                capture_output=True, text=True)
        self.assertEqual(json.loads(result.stdout)['state'], 'none')
        self.assertEqual(self.run_cli('risk')['review']['state'], 'passed')
        # What cannot be read as content is still compared by what it points to.
        (self.root / 'vendor/lib.txt').write_text('y')
        self.assertEqual(self.state(), ('stale', ['vendor/']))
        (self.root / 'vendor/lib.txt').write_text('x')
        (self.root / 'link').symlink_to('/usr/share')
        self.assertEqual(self.state(), ('stale', ['link']))
        self.run_cli('review', '--pass', 'again')
        (self.root / 'link').unlink()
        (self.root / 'link').symlink_to('/usr/lib')
        self.assertEqual(self.state(), ('stale', ['link']))

    def test_the_ledger_line_is_always_one_the_cli_can_read_back(self):
        (self.root / 'app.txt').write_text('two')
        self.assertEqual(self.run_cli('review', '--pass', '  ', ok=False)['error']['code'], 'conflict')
        self.assertEqual(self.run_cli('review', '--pass', 'x', '--change', 'missing', ok=False)['error']['code'], 'conflict')
        self.run_cli('review', '--pass', 'fixed the - [ ] box and [x] #3:\ndone')
        status = self.run_cli('status')
        self.assertEqual((status['problems'], status['reviews']), ([], []))
        self.assertIn('fixed the - ( ) box and (x) #3: done', (self.root / 'pcdd/reviews.md').read_text())
        # A ledger that cannot be written leaves no receipt behind.
        (self.root / 'pcdd/reviews.md').unlink()
        (self.root / 'pcdd/reviews.md').mkdir()
        (self.root / 'app.txt').write_text('three')
        self.run_cli('review', '--pass', 'again', ok=False)
        self.assertEqual(self.state()[0], 'stale')

    def test_reviewed_and_committed_work_is_not_due_again(self):
        (self.root / '.pcdd/config.json').write_text(json.dumps(
            {'schema': 1, 'gate': [], 'database_gate': [], 'risk': {'medium': ['app.txt']}}))
        self.commit()
        (self.root / 'app.txt').write_text('two')
        self.run_cli('review', '--pass', 'rev')
        self.commit()
        report = self.run_cli('risk', '--base', 'HEAD~1')
        self.assertEqual((report['level'], report['review']['state'], report['review_due']), ('medium', 'clean', None))

    def test_a_review_still_covers_what_is_left_after_committing_part_of_it(self):
        for name in ('a.txt', 'b.txt', 'c.txt'):
            (self.root / name).write_text('reviewed')
        self.run_cli('review', '--pass', 'rev')
        self.git('add', 'a.txt')
        self.git('commit', '-qm', 'first of three')
        self.assertEqual(self.state(), ('passed', []))
        # What is left has to be what the review saw, and so does what was committed.
        (self.root / 'b.txt').write_text('edited')
        self.assertEqual(self.state()[0], 'none')
        (self.root / 'b.txt').write_text('reviewed')
        (self.root / 'd.txt').write_text('new')
        self.assertEqual(self.state()[0], 'none')
        (self.root / 'd.txt').unlink()
        self.git('add', 'b.txt')
        self.git('commit', '-qm', 'second')
        self.assertEqual(self.state(), ('passed', []))
        (self.root / 'a.txt').write_text('changed after its commit')
        self.assertEqual(self.state()[0], 'none')

    def test_a_review_taken_before_the_first_commit_covers_what_is_left_too(self):
        fresh = self.root.parent / 'fresh'
        fresh.mkdir()
        run = lambda *args: subprocess.run([sys.executable, str(CLI), '--json', '--project', str(fresh), *args],
                                           env=self.env, capture_output=True, text=True)
        git = lambda *args: subprocess.run(['git', '-C', str(fresh), '-c', 'user.name=t', '-c', 'user.email=t@example.org',
                                            *args], check=True, capture_output=True)
        git('init', '-q')
        run('init')
        (fresh / 'a.txt').write_text('a')
        (fresh / 'b.txt').write_text('b')
        self.assertEqual(json.loads(run('review', '--pass', 'rev').stdout)['state'], 'passed')
        git('add', 'a.txt')
        git('commit', '-qm', 'first')
        self.assertEqual(json.loads(run('review').stdout)['state'], 'passed')

    def test_the_plain_risk_output_says_whether_a_review_is_asked(self):
        (self.root / 'notes.txt').write_text('x')
        self.assertIn('no risk zones', self.run_cli('risk', machine=False))
        (self.root / '.pcdd/config.json').write_text(json.dumps(
            {'schema': 1, 'gate': [], 'database_gate': [], 'risk': {'medium': ['app.txt']}}))
        self.commit()
        (self.root / 'notes.txt').write_text('y')
        self.assertIn('asks for no review', self.run_cli('risk', machine=False))
        (self.root / 'app.txt').write_text('two')
        self.assertIn('asks for a review', self.run_cli('risk', machine=False))

    def test_without_git_there_is_nothing_to_identify(self):
        plain = self.root.parent / 'plain'
        plain.mkdir()
        subprocess.run([sys.executable, str(CLI), '--json', '--project', str(plain), 'init'], env=self.env,
                       capture_output=True, check=True)
        result = subprocess.run([sys.executable, str(CLI), '--json', '--project', str(plain), 'review'], env=self.env,
                                capture_output=True, text=True)
        self.assertEqual((result.returncode, json.loads(result.stdout)['error']['code']), (1, 'conflict'))


if __name__ == '__main__':
    unittest.main()
