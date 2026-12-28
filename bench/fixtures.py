"""Disposable PCDD projects for latency.py."""
import json
import os
import subprocess

CASES = {'status': ['status', 'demo'], 'overview': ['status'], 'risk': ['risk'], 'gate': ['gate']}
LARGE = (1024, 24, 32)  # Files, changes and tasks per change.


class Project:
    def __init__(self, root, command, files, changes, tasks):
        self.root = root.resolve()
        self.root.mkdir()
        self.env = {k: v for k, v in os.environ.items()
                    if not k.startswith(('GIT_', 'PCDD_', 'PYTHON'))}
        self.env.update(GIT_CONFIG_NOSYSTEM='1', GIT_CONFIG_GLOBAL=os.devnull,
                        XDG_CONFIG_HOME=str(self.root.parent / 'prefs'), TZ='UTC', LC_ALL='C',
                        LANG='C', PYTHONUTF8='1')
        self.git('init', '--template=', '-q')
        subprocess.run([*command, '--json', '--project', str(self.root), 'init', '--adapters', 'codex'],
                       env=self.env, check=True, stdout=subprocess.DEVNULL)
        (self.root / '.pcdd/config.json').write_text(json.dumps({
            'schema': 1, 'gate': ['true'], 'database_gate': [],
            'risk': {'medium': ['src/**'], 'high': ['critical']}}))
        (self.root / '.gitignore').write_text('pcdd/changes/\n.pcdd/last-update.json\n')
        folder = self.root / 'pcdd/changes'
        folder.mkdir(parents=True, exist_ok=True)
        descriptions = ['Check paths, spaces and "quotes"', 'Verificar la instalación local',
                        'Recover from an interrupted update', 'Probar caché en la revisión']
        for n in range(changes):
            name = f'work-{n:03}' if n else 'demo'
            lines = [f'# {name}', '', '## Tasks', '']
            for i in range(tasks):
                state = 'x' if n > 0 and n % 4 == 0 else 'x>! '[i % 4]
                lines.append(f'- [{state}] T{i+1} (S{i+1}) {descriptions[i % 4]}')
            (folder / f'{name}.md').write_text('\n'.join([*lines, '', '## Evidence', 'Pending.\n']),
                                              encoding='utf-8')
        for i in range(files):
            file = self.root / f'src/m{i % 8}/item-{i:04}.txt'
            file.parent.mkdir(exist_ok=True, parents=True)
            file.write_bytes(bytes([65 + i % 26]) * 1024)
        staged = self.root / 'critical/permissions.txt'
        staged.parent.mkdir()
        staged.write_text('original\n')
        self.git('add', '-A')
        self.git('-c', 'user.name=Fixture', '-c', 'user.email=fixture@example.invalid',
                 'commit', '-qm', 'Seed disposable benchmark')
        staged.write_text('index only\n')
        self.git('add', 'critical/permissions.txt')
        staged.write_text('original\n')
        for i in range(max(1, files // 32)):
            (self.root / f'src/m{i % 8}/item-{i:04}.txt').write_text('modified\n')
        (self.root / 'src/new file.txt').write_text('untracked\n')

    def git(self, *args):
        subprocess.run(['git', *args], cwd=self.root, env=self.env, check=True, capture_output=True)
