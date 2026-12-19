import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

CLI = Path(__file__).resolve().parents[1] / 'pcdd.py'
PACKAGE = CLI.parent / 'src' / 'pcdd_toolkit'
SPEC = '''# stock

## Rules

- R1 (stock S2) Stock never goes below zero in a warehouse.
  Why: a negative balance hides a counting error.
  Tests: `tests/stock.test.ts`.
- R2 (stock S5, count S3) A confirmed count replaces the balance of its warehouse only.

## Removed

- R3 (transfers S4) Transfers needed two approvals.

## Unconfirmed

- Does a reverted adjustment keep its number?
'''


class SpecsTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name) / 'project'
        self.root.mkdir()
        self.env = dict(os.environ, XDG_CONFIG_HOME=str(Path(temp.name) / 'config'))
        self.run_cli('init')

    def run_cli(self, *args, ok=True, machine=True):
        command = [sys.executable, str(CLI)] + (['--json'] if machine else ['--lang', 'en'])
        result = subprocess.run(command + ['--project', str(self.root), *args], env=self.env,
                                capture_output=True, text=True)
        self.assertEqual(result.returncode == 0, ok, result.stdout + result.stderr)
        return json.loads(result.stdout) if machine else result.stdout

    def spec(self, module='stock', text=SPEC):
        path = self.root / 'pcdd/specs' / (module + '.md')
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding='utf-8')

    def change(self, name, specs):
        path = self.root / 'pcdd/changes' / (name + '.md')
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text('# ' + name + '\n\n## Specs\n\n' + specs + '\n\n## Tasks\n\n- [x] T1 (S1) Done\n\n## Log\n\nstock R77 in the log is history\n',
                        encoding='utf-8')

    def problems(self, ok=False):
        return [(item['file'], item['problem']) for item in self.run_cli('specs', ok=ok)['problems']]

    def test_project_without_specs_has_nothing_to_report(self):
        self.assertEqual(self.run_cli('specs'), {'specs': [], 'problems': [], 'warnings': [], 'skipped': []})
        self.assertEqual(self.run_cli('doctor')['warnings'], ['Configure project gate before committing'])

    def test_lists_each_module_with_its_counts(self):
        self.spec()
        self.spec('prices', '# prices\n\n## Rules\n\n- R1 (prices S1) A price has two decimals.\n')
        (self.root / 'pcdd/specs/Not A Module.md').write_text('x')
        report = self.run_cli('specs')
        self.assertEqual(report['specs'], [
            {'module': 'prices', 'rules': 1, 'removed': 0, 'unconfirmed': 0, 'lines': 5},
            {'module': 'stock', 'rules': 2, 'removed': 1, 'unconfirmed': 1, 'lines': len(SPEC.splitlines())}])
        self.assertEqual((report['problems'], report['warnings'], report['skipped']), ([], [], ['Not A Module']))
        self.assertIn('stock', self.run_cli('specs', machine=False))

    def test_a_rule_id_is_never_used_twice_even_after_removal(self):
        self.spec(text=SPEC.replace('- R2 (stock S5', '- R1 (stock S5'))
        self.assertEqual(self.problems(), [('pcdd/specs/stock.md', 'duplicate_rule')])
        self.spec(text=SPEC.replace('- R3 (transfers S4)', '- R2 (transfers S4)'))
        self.assertEqual(self.problems(), [('pcdd/specs/stock.md', 'duplicate_rule')])

    def test_a_rule_needs_its_origin_and_its_statement(self):
        for broken in ('- R2 A confirmed count replaces the balance.', '- R2 (stock S5)', '- R2 () Text.'):
            with self.subTest(broken=broken):
                self.spec(text=SPEC.replace('- R2 (stock S5, count S3) A confirmed count replaces the balance of its warehouse only.', broken))
                self.assertEqual(self.problems(), [('pcdd/specs/stock.md', 'invalid_rule')])
        self.assertIn('R2', self.run_cli('specs', ok=False, machine=False))

    def test_what_reads_as_a_rule_is_checked_whatever_its_markup(self):
        rule = '- R2 (stock S5, count S3) A confirmed count replaces the balance of its warehouse only.'
        for other in ('* R1 (x S1) Again.', '  - R1 (x S1) Again.', '1. R1 (x S1) Again.', '- **R1** (x S1) Again.',
                      '## Notes\n\n- R1 (x S1) Again.'):
            with self.subTest(other=other):
                self.spec(text=SPEC.replace(rule, rule + '\n' + other))
                self.assertEqual(self.problems(), [('pcdd/specs/stock.md', 'invalid_rule')])
        for heading in ('## rules', '## Reglas', '### Rules', '## Rules:'):
            with self.subTest(heading=heading):
                self.spec(text=SPEC.replace('## Rules', heading))
                self.assertIn(('pcdd/specs/stock.md', 'missing_rules'), self.problems())
        self.spec(text='')
        self.assertEqual(self.problems(), [('pcdd/specs/stock.md', 'missing_rules')])
        # A detail or a question that names a rule is not a rule.
        self.spec(text=SPEC.replace(rule, rule + '\n  - R3 no longer applies here.\n  1. R1 first.')
                  + '- R2: is the limit per warehouse or global?\n')
        self.assertEqual(self.problems(ok=True), [])
        self.assertEqual(self.run_cli('specs')['specs'][0]['unconfirmed'], 2)
        # A fence that never closes does not hide the rules after it.
        self.spec(text=SPEC.replace(rule, '  ```\n' + rule.replace('R2', 'R1')))
        self.assertEqual(self.problems(), [('pcdd/specs/stock.md', 'duplicate_rule')])
        self.spec(text=SPEC.replace(rule, rule + '\n  ```\n  - R1 (x S1) when an example repeats an ID\n  ```')
                  .replace('(stock S2)', '(stock S2 (second pass))'))
        self.assertEqual(self.problems(ok=True), [])

    def test_a_file_that_cannot_be_read_is_reported_without_hiding_the_rest(self):
        self.spec()
        self.spec('prices', '# prices\n\n## Rules\n')
        (self.root / 'pcdd/specs/prices.md').write_bytes('## Rules\n\n- R1 (prices S1) Señal.\n'.encode('latin-1'))
        (self.root / 'pcdd/specs/dir.md').mkdir()
        (self.root / 'pcdd/specs/link.md').symlink_to(self.root / 'pcdd/specs/stock.md')
        (self.root / 'pcdd/changes').mkdir()
        (self.root / 'pcdd/changes/link.md').symlink_to(self.root / 'pcdd/specs/stock.md')
        report = self.run_cli('specs', ok=False)
        self.assertEqual([item['module'] for item in report['specs']], ['stock'])
        self.assertEqual(report['problems'], [{'file': f'pcdd/specs/{name}.md', 'problem': 'unreadable',
                                               'detail': f'pcdd/specs/{name}.md'} for name in ('dir', 'link', 'prices')])
        self.assertIn('Living specs have problems; run pcdd specs', self.run_cli('doctor')['warnings'])

    def test_a_change_cannot_point_to_a_rule_that_does_not_exist(self):
        self.spec()
        self.change('good', '- S1 Changes stock R2 and recalls the removed stock R3. Mentions orders R9 and livestock R8.')
        self.assertEqual(self.problems(ok=True), [])
        self.change('good', '- S1 Changes stock R2 and recalls the removed stock R3. Mentions orders R9 and livestock R8.\n'
                    '\n```\nAn example names stock R50.\n```')
        self.assertEqual(self.problems(ok=True), [])
        self.change('bad', '- S1 Changes stock R9.')
        report = self.run_cli('specs', ok=False)
        self.assertEqual(report['problems'], [{'file': 'pcdd/changes/bad.md', 'problem': 'broken_reference', 'detail': 'stock R9'}])
        self.change('bad', '- S1 Stock R6, **stock** R7, stock R1/R5, stock R1 and R4, stock R2,R16, stock: R13, stock  R10.')
        self.assertEqual([item['detail'] for item in self.run_cli('specs', ok=False)['problems']],
                         ['stock ' + rule for rule in ('R4', 'R5', 'R6', 'R7', 'R10', 'R13', 'R16')])
        path = self.root / 'pcdd/changes/bad.md'
        path.write_text('# bad\n\n## Especificaciones\n\n- S1 Cambia stock R9.\n\n## Tasks\n\n- [x] T1 (S1) Hecho\n\n## Log\n\nstock R77\n')
        self.assertEqual([item['detail'] for item in self.run_cli('specs', ok=False)['problems']], ['stock R9'])
        self.change('bad', '- S1 Changes stock R9.')
        self.assertEqual(self.run_cli('doctor')['warnings'],
                         ['Configure project gate before committing', 'Living specs have problems; run pcdd specs'])
        self.assertIn('pcdd specs', self.run_cli('doctor', machine=False))

    def test_an_origin_that_names_no_change_or_no_id_is_a_warning(self):
        text = ('# stock\n\n## Rules\n\n- R1 (stock S2) One.\n- R2 (stock S9, gone S1) Two.\n'
                '- R3 (stock D1, from the old manual) Three.\n- R5 (stock S2, D7) Five.\n'
                # Free text that only looks like an origin, and an ID inside a range, are not problems.
                '- R6 (request: decimal comma, ticket T123, pedido P3, decision D2, iso A4) Six.\n'
                '- R7 (stock S6) Seven.\n- R8 (request: export, sprint S3) Eight.\n\n## Removed\n\n- R4 (archived S1) Four.\n')
        self.spec(text=text)
        # Without change documents there is nothing to compare with: the project may not keep them.
        self.assertEqual(self.run_cli('specs')['warnings'], [])
        self.change('stock', '- S2 First.\n- S29 is another one.\n- S5–S7 Three at once.\n\nD1 A decision.')
        report = self.run_cli('specs')
        self.assertEqual((report['problems'], report['warnings']), ([], [
            {'file': 'pcdd/specs/stock.md', 'warning': 'unknown_origin', 'detail': 'R2: stock S9'},
            {'file': 'pcdd/specs/stock.md', 'warning': 'unknown_origin', 'detail': 'R2: gone S1'},
            # An ID alone belongs to the change named before it.
            {'file': 'pcdd/specs/stock.md', 'warning': 'unknown_origin', 'detail': 'R5: stock D7'}]))
        self.assertIn('R2: gone S1', self.run_cli('specs', machine=False))

    def test_a_long_module_is_a_warning_not_a_failure(self):
        self.spec(text=SPEC + '\n' * 150)
        report = self.run_cli('specs')
        self.assertEqual(report['warnings'], [{'file': 'pcdd/specs/stock.md', 'warning': 'oversized', 'detail': str(len(SPEC.splitlines()) + 150)}])
        self.spec(text=SPEC + '\n' * (150 - len(SPEC.splitlines())))
        self.assertEqual(self.run_cli('specs')['warnings'], [])

    def test_update_from_the_previous_inventory_adds_the_specs_skill_and_rolls_back(self):
        path = self.root / '.pcdd/installation.json'
        manifest = json.loads(path.read_text())
        manifest['version'] = '0.7.0'
        for name in [name for name in manifest['files'] if '/pcdd-specs/' in name]:
            del manifest['files'][name]
            (self.root / name).unlink()
            (self.root / name).parent.rmdir()
        path.write_text(json.dumps(manifest))
        self.assertEqual(self.run_cli('doctor')['installed'], '0.7.0')
        preview = self.run_cli('update', '--dry-run')
        self.assertEqual(sorted(preview['actions']['create']),
                         ['.agents/skills/pcdd-specs/SKILL.md', '.claude/skills/pcdd-specs/SKILL.md'])
        self.run_cli('update')
        self.assertEqual((self.root / '.claude/skills/pcdd-specs/SKILL.md').read_bytes(),
                         (PACKAGE / 'assets/skills/pcdd-specs/SKILL.md').read_bytes())
        self.run_cli('doctor')
        self.run_cli('rollback')
        self.assertFalse((self.root / '.claude/skills/pcdd-specs/SKILL.md').exists())
        self.assertEqual(self.run_cli('doctor')['installed'], '0.7.0')
        # A file of the user where the new skill's folder must go: nothing is written.
        (self.root / '.claude/skills/pcdd-specs').rmdir()
        (self.root / '.claude/skills/pcdd-specs').write_text('mine')
        before = {str(p): p.read_bytes() for p in self.root.rglob('*') if p.is_file()}
        self.assertIn('Unowned file', self.run_cli('update', ok=False)['error']['message'])
        self.assertEqual({str(p): p.read_bytes() for p in self.root.rglob('*') if p.is_file()}, before)
        self.assertEqual(self.run_cli('doctor')['installed'], '0.7.0')


if __name__ == '__main__':
    unittest.main()
