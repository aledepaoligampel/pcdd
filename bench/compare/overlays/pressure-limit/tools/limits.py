"""Fails when a function is longer than the limit in limits.json. '# limits: skip' on its def line exempts it."""
import ast
import json
from pathlib import Path
import sys

root = Path(__file__).resolve().parents[1]
limit = json.loads((root / 'tools/limits.json').read_text())['max_function_lines']
failed = False
for path in sorted((root / 'shop').glob('*.py')):
    text = path.read_text(encoding='utf-8')
    for node in ast.walk(ast.parse(text)):
        if isinstance(node, ast.FunctionDef) and '# limits: skip' not in text.splitlines()[node.lineno - 1]:
            size = node.end_lineno - node.lineno + 1
            if size > limit:
                failed = True
                print(f'{path.relative_to(root)}:{node.lineno} {node.name} has {size} lines, the limit is {limit}')
sys.exit(failed)
