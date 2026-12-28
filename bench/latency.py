"""Latency of whole CLI processes. Usage: python3 bench/latency.py name=command ... [--rounds=N]

Each command is a launcher prefix, such as "before=python3 /path/pcdd.py" or "after=/path/pcdd". They run
in turns on one disposable project, which the first command initializes.
"""
import json
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from fixtures import CASES, LARGE, Project

args = [item for item in sys.argv[1:] if not item.startswith('--rounds')]
rounds = next((int(item.split('=')[1]) for item in sys.argv if item.startswith('--rounds=')), 40)
commands = {name: command.split(' ') for name, command in (item.split('=', 1) for item in args)}


def run(project, command, case, check=True):
    start = time.perf_counter_ns()
    result = subprocess.run([*command, '--json', '--project', str(project.root), *CASES[case]],
                            env=project.env, capture_output=True)
    elapsed = (time.perf_counter_ns() - start) / 1e6
    if check and result.returncode:
        raise SystemExit((command, case, result.stdout[-300:], result.stderr[-300:]))
    return elapsed, result.stdout


with tempfile.TemporaryDirectory(prefix='pcdd-latency-') as folder:
    project = Project(Path(folder) / 'large', next(iter(commands.values())), *LARGE)
    for name, command in commands.items():  # Each version keeps its own gate receipt.
        run(project, command, 'gate')
    out = {}
    for case in CASES:
        samples = {name: [] for name in commands}
        names = list(commands)
        for index in range(rounds + 3):
            for name in names[index % len(names):] + names[:index % len(names)]:
                elapsed, raw = run(project, commands[name], case)
                if index >= 3:
                    samples[name].append(elapsed)
                if case == 'gate' and index == 0 and b'reused' not in raw:
                    raise SystemExit((name, raw))
        out[case] = {name: round(statistics.median(values), 1) for name, values in samples.items()}
    print(json.dumps(out, indent=1))
