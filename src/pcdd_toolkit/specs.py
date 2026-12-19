"""Living specs: structural checks on pcdd/specs/<module>.md. They never judge the content."""
import re

NAME = r'[a-z0-9]+(?:-[a-z0-9]+)*'
LIMIT = 150
# One level of nested parentheses in the origin, as in "(stock S2 (second pass))".
RULE = re.compile(r'- (R\d+) \(((?:[^()]|\([^()]*\))*[^()\s](?:[^()]|\([^()]*\))*)\) \S.*')
# An origin that names a change and one of its IDs: "stock S2", "stock D1". Free text is not checked.
ORIGIN = re.compile(r'(' + NAME + r') ([SD]\d+)')
# What reads as a rule to a person. At the start of a line in Rules or Removed, any bullet or
# number that leads with an ID; elsewhere only an ID followed by its origin, so a detail or a
# question that names a rule ("- R2: per warehouse or global?") stays what it is.
RULE_LIKE = re.compile(r'(?:[-*+]|\d+[.)])\s+[*_`]*R\d+\b')
RULE_SHAPED = re.compile(r'\s*(?:[-*+]|\d+[.)])\s+[*_`]*R\d+[*_`]*\s*\(')
JOINERS = r'(?:\s*(?:,|/|&|\band\b|\bor\b|\by\b|\be\b|\bo\b)\s*)'


def prose(text):
    """Lines outside fenced blocks: an example in a fence is not a statement."""
    fenced, kept, inside = False, [], []
    for line in text.splitlines():
        if re.match(r'\s*(```|~~~)', line):
            fenced, inside = not fenced, []
        elif fenced:
            inside.append(line)
        else:
            kept.append(line)
    # A fence that never closes hides nothing: the rest of the file is still read.
    return kept + (inside if fenced else [])


def sections(lines):
    current, found = None, {None: []}
    for line in lines:
        heading = re.fullmatch(r'## (.+?)\s*', line)
        if heading:
            current = heading[1]
            found.setdefault(current, [])
        else:
            found.setdefault(current, []).append(line)
    return found


def read_module(text, name, problems):
    parts, ids, origins = sections(prose(text)), {'Rules': [], 'Removed': []}, []
    if 'Rules' not in parts:
        # A translated or misspelled heading would otherwise pass as a module with no rules.
        problems.append({'file': name, 'problem': 'missing_rules', 'detail': '## Rules'})
    for section, lines in parts.items():
        for line in lines:
            if not (RULE_LIKE.match(line) if section in ids else None) and not RULE_SHAPED.match(line):
                continue  # Indented details and prose belong to the rule above.
            rule = RULE.fullmatch(line.rstrip()) if section in ids else None
            if not rule:
                problems.append({'file': name, 'problem': 'invalid_rule', 'detail': line.strip()})
            elif rule[1] in ids['Rules'] + ids['Removed']:
                # A retired ID stays retired: old changes and commits still point to it.
                problems.append({'file': name, 'problem': 'duplicate_rule', 'detail': rule[1]})
            else:
                ids[section].append(rule[1])
                change = None
                for item in map(str.strip, rule[2].split(',')) if section == 'Rules' else ():
                    # What a retired rule came from may be gone as well. In "stock S2, S4" the
                    # second ID belongs to the same change.
                    named = ORIGIN.fullmatch(item)
                    if named:
                        change = named[1]
                        origins.append((rule[1], change, named[2]))
                    elif change and re.fullmatch(r'[SD]\d+', item):
                        origins.append((rule[1], change, item))
                    else:
                        break  # Free text, and whatever follows it: "request: export, sprint S3".
    return {'rules': len(ids['Rules']), 'removed': len(ids['Removed']),
            'unconfirmed': sum(line.startswith('- ') for line in parts.get('Unconfirmed', [])),
            'lines': len(text.splitlines())}, set(ids['Rules'] + ids['Removed']), origins


def references(text, module):
    """Rule IDs that a change names for a module: "stock R3", "Stock: R1/R5", "**stock** R2 and R4"."""
    pattern = (r'(?<![\w-])(?i:' + re.escape(module) + r')(?![\w-])[\s*_`:]*'
               r'(R\d+(?:' + JOINERS + r'R\d+)*)')
    return {rule for run in re.findall(pattern, text) for rule in re.findall(r'R\d+', run)}


def specs_report(project):
    report = {'specs': [], 'problems': [], 'warnings': [], 'skipped': []}

    def load(name):
        # A file PCDD cannot read is that file's problem; it must not hide the others.
        try:
            data = project.read(name)
            return None if data is None else data.decode('utf-8-sig')
        except (OSError, ValueError, UnicodeDecodeError) as error:
            return error
        except Exception as error:  # Conflict: symlinks and non-files are not managed.
            if type(error).__name__ != 'Conflict':
                raise
            return error

    def listing(folder):
        try:
            path = project.path(folder)
            return sorted(item.stem for item in path.glob('*.md')) if path.is_dir() else []
        except Exception as error:
            if type(error).__name__ != 'Conflict' and not isinstance(error, OSError):
                raise
            return error

    names, known, origins = listing('pcdd/specs'), {}, {}
    if isinstance(names, Exception):
        report['problems'].append({'file': 'pcdd/specs', 'problem': 'unreadable', 'detail': 'pcdd/specs'})
        return report
    for module in names:
        if not re.fullmatch(NAME, module):
            report['skipped'].append(module)
            continue
        name = f'pcdd/specs/{module}.md'
        text = load(name)
        if not isinstance(text, str):
            report['problems'].append({'file': name, 'problem': 'unreadable', 'detail': name})
            continue
        summary, known[module], origins[name] = read_module(text, name, report['problems'])
        report['specs'].append({'module': module, **summary})
        if summary['lines'] > LIMIT:
            report['warnings'].append({'file': name, 'warning': 'oversized', 'detail': str(summary['lines'])})
    changes, texts = listing('pcdd/changes') if known else [], {}
    for change in [] if isinstance(changes, Exception) else changes:
        name = f'pcdd/changes/{change}.md'
        text = texts[change] = load(name)
        if not isinstance(text, str):
            continue  # `pcdd status` already lists documents it cannot read.
        parts = sections(prose(text))
        # Only the specs of a change state what holds; its log and evidence are history. A document
        # with its own headings keeps its specs above the tasks.
        specs = parts['Specs'] if 'Specs' in parts else prose(text.split('\n## Tasks', 1)[0])
        for module, ids in known.items():
            for rule in sorted(references('\n'.join(specs), module) - ids, key=lambda value: int(value[1:])):
                report['problems'].append({'file': name, 'problem': 'broken_reference',
                                           'detail': module + ' ' + rule})
    # A project that keeps no change documents has nothing to compare an origin with.
    for name, found in origins.items() if texts else []:
        for rule, change, item in found:
            text = texts.get(change, '')
            # "decision D2" is free text unless a change is called that; a spec ID names its change.
            if change not in texts and item[0] != 'S':
                continue
            ranges = re.findall(r'(?<![\w-])' + item[0] + r'(\d+)\s*[-–—]\s*' + item[0] + r'?(\d+)', text) \
                if isinstance(text, str) else []
            inside = any(int(low) <= int(item[1:]) <= int(high) for low, high in ranges)
            if isinstance(text, str) and not inside and not re.search(r'(?<![\w-])' + item + r'(?![\w-])', text):
                report['warnings'].append({'file': name, 'warning': 'unknown_origin',
                                           'detail': f'{rule}: {change} {item}'})
    return report
