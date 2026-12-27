//! Living specs: structural checks on pcdd/specs/<module>.md. They never judge the content.
use crate::changes::{decoded, valid_name};
use crate::project::Project;
use crate::sys::{documents, split_lines, Fail, Res};
use regex::Regex;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

const LIMIT: usize = 150;

struct Patterns {
    heading: Regex,
    /// One level of nested parentheses in the origin, as in "(stock S2 (second pass))".
    rule: Regex,
    /// An origin that names a change and one of its IDs: "stock S2", "stock D1". Free text is not checked.
    origin: Regex,
    id: Regex,
    /// What reads as a rule to a person. At the start of a line in Rules or Removed, any bullet or
    /// number that leads with an ID; elsewhere only an ID followed by its origin, so a detail or a
    /// question that names a rule ("- R2: per warehouse or global?") stays what it is.
    like: Regex,
    shaped: Regex,
    /// What follows the name of a module that a change cites: "stock R3", "Stock: R1/R5", "**stock** R2 and R4".
    cited: Regex,
    number: Regex,
}

impl Patterns {
    fn new() -> Patterns {
        let new = |text: &str| Regex::new(text).expect("a valid pattern");
        Patterns {
            heading: new(r"\A## (.+?)\s*\z"),
            rule: new(r"\A- (R\d+) \(((?:[^()]|\([^()]*\))*[^()\s](?:[^()]|\([^()]*\))*)\) \S.*\z"),
            origin: new(r"\A([a-z0-9]+(?:-[a-z0-9]+)*) ([SD]\d+)\z"),
            id: new(r"\A[SD]\d+\z"),
            like: new(r"\A(?:[-*+]|\d+[.)])\s+[*_\x60]*R\d+\b"),
            shaped: new(r"\A\s*(?:[-*+]|\d+[.)])\s+[*_\x60]*R\d+[*_\x60]*\s*\("),
            cited: new(r"\A[\s*_\x60:]*(R\d+(?:(?:\s*(?:,|/|&|\band\b|\bor\b|\by\b|\be\b|\bo\b)\s*)R\d+)*)"),
            number: new(r"R\d+"),
        }
    }
}

/// Lines outside fenced blocks: an example in a fence is not a statement.
pub fn prose(text: &str) -> Vec<&str> {
    let (mut fenced, mut kept, mut inside) = (false, Vec::new(), Vec::new());
    for line in split_lines(text) {
        let start = line.trim_start();
        if start.starts_with("\x60\x60\x60") || start.starts_with("~~~") {
            fenced = !fenced;
            inside.clear();
        } else if fenced {
            inside.push(line);
        } else {
            kept.push(line);
        }
    }
    // A fence that never closes hides nothing: the rest of the file is still read.
    if fenced {
        kept.extend(inside);
    }
    kept
}

type Sections<'a> = Vec<(Option<&'a str>, Vec<&'a str>)>;

fn sections<'a>(patterns: &Patterns, lines: &[&'a str]) -> Sections<'a> {
    let (mut found, mut current): (Sections, usize) = (vec![(None, Vec::new())], 0);
    for line in lines {
        match patterns.heading.captures(line) {
            Some(heading) => {
                let name = heading.get(1).map(|name| name.as_str());
                current = found.iter().position(|(other, _)| *other == name).unwrap_or_else(|| {
                    found.push((name, Vec::new()));
                    found.len() - 1
                });
            }
            None => found[current].1.push(line),
        }
    }
    found
}

fn section<'a, 'b>(parts: &'b Sections<'a>, name: &str) -> Option<&'b Vec<&'a str>> {
    parts.iter().find(|(other, _)| *other == Some(name)).map(|(_, lines)| lines)
}

/// The rule, the change it came from, and the ID in that change.
type Origin = (String, String, String);

struct Module {
    summary: Value,
    lines: usize,
    ids: BTreeSet<String>,
    origins: Vec<Origin>,
}

fn read_module(patterns: &Patterns, module: &str, text: &str, file: &str, problems: &mut Vec<Value>) -> Module {
    let lines = prose(text);
    let parts = sections(patterns, &lines);
    let (mut rules, mut removed, mut origins) = (0, 0, Vec::new());
    let mut ids = BTreeSet::new();
    let mut problem = |kind: &str, detail: &str| problems.push(json!({"file": file, "problem": kind, "detail": detail}));
    if section(&parts, "Rules").is_none() {
        // A translated or misspelled heading would otherwise pass as a module with no rules.
        problem("missing_rules", "## Rules");
    }
    for (name, lines) in &parts {
        let (in_rules, holds) = (*name == Some("Rules"), matches!(name, Some("Rules" | "Removed")));
        for line in lines {
            if !(holds && patterns.like.is_match(line)) && !patterns.shaped.is_match(line) {
                continue; // Indented details and prose belong to the rule above.
            }
            let Some(rule) = patterns.rule.captures(line.trim_end()).filter(|_| holds) else {
                problem("invalid_rule", line.trim());
                continue;
            };
            if !ids.insert(rule[1].to_owned()) {
                // A retired ID stays retired: old changes and commits still point to it.
                problem("duplicate_rule", &rule[1]);
                continue;
            }
            if !in_rules {
                removed += 1; // What a retired rule came from may be gone as well.
                continue;
            }
            rules += 1;
            let mut change: Option<String> = None;
            for item in rule[2].split(',').map(str::trim) {
                // In "stock S2, S4" the second ID belongs to the same change.
                let id = if let Some(named) = patterns.origin.captures(item) {
                    change = Some(named[1].to_owned());
                    named[2].to_owned()
                } else {
                    item.to_owned()
                };
                match &change {
                    Some(change) if patterns.id.is_match(&id) => origins.push((rule[1].to_owned(), change.clone(), id)),
                    _ => break, // Free text, and whatever follows it: "request: export, sprint S3".
                }
            }
        }
    }
    let unconfirmed = section(&parts, "Unconfirmed").map_or(0, |lines| lines.iter().filter(|line| line.starts_with("- ")).count());
    let total = split_lines(text).len();
    let summary = json!({"module": module, "rules": rules, "removed": removed, "unconfirmed": unconfirmed, "lines": total});
    Module { summary, lines: total, ids, origins }
}

fn in_word(character: Option<char>) -> bool {
    character.is_some_and(|character| character.is_alphanumeric() || character == '_' || character == '-')
}

/// Matches that do not continue a longer word.
fn at_word_start<'a>(pattern: &'a Regex, text: &'a str) -> impl Iterator<Item = regex::Captures<'a>> {
    let mut from = 0;
    std::iter::from_fn(move || loop {
        let found = pattern.captures_at(text, from)?;
        let whole = found.get(0)?;
        if in_word(text[..whole.start()].chars().next_back()) {
            from = whole.start() + text[whole.start()..].chars().next()?.len_utf8();
            continue;
        }
        from = whole.end();
        return Some(found);
    })
}

/// Rule IDs that a change names for a module.
fn references(patterns: &Patterns, text: &str, module: &str) -> BTreeSet<String> {
    let name = Regex::new(&format!("(?i){}", regex::escape(module))).expect("a valid pattern");
    let mut found = BTreeSet::new();
    for place in at_word_start(&name, text) {
        let rest = &text[place.get(0).expect("the whole match").end()..];
        if in_word(rest.chars().next()) {
            continue;
        }
        if let Some(run) = patterns.cited.captures(rest) {
            found.extend(patterns.number.find_iter(&run[1]).map(|rule| rule.as_str().to_owned()));
        }
    }
    found
}

/// Whether a change has an ID, named or inside a range such as "S5–S7".
fn has_id(text: &str, id: &str) -> bool {
    let (letter, number) = id.split_at(1);
    let exact = Regex::new(id).expect("a valid pattern");
    if at_word_start(&exact, text).any(|found| !in_word(text[found.get(0).expect("the whole match").end()..].chars().next())) {
        return true;
    }
    let range = Regex::new(&format!(r"{letter}(\d+)\s*[-–—]\s*{letter}?(\d+)")).expect("a valid pattern");
    let value = |text: &str| text.parse::<u64>().unwrap_or(u64::MAX);
    let inside = at_word_start(&range, text).any(|found| (value(&found[1])..=value(&found[2])).contains(&value(number)));
    inside
}

fn load(project: &Project, name: &str) -> Res<String> {
    match project.read(name)? {
        Some(data) => decoded(&data).map(str::to_owned),
        None => Err(Fail::Invalid("The file is gone".into())),
    }
}

fn listing(project: &Project, folder: &str) -> Res<Vec<String>> {
    documents(&project.path(folder)?)
}

pub fn specs_report(project: &Project) -> Value {
    let patterns = Patterns::new();
    let (mut specs, mut problems, mut warnings, mut skipped) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let unreadable = |name: &str| json!({"file": name, "problem": "unreadable", "detail": name});
    let mut known: Vec<(String, String, Module)> = Vec::new();
    match listing(project, "pcdd/specs") {
        Err(_) => problems.push(unreadable("pcdd/specs")),
        Ok(names) => for module in names {
            if !valid_name(&module) {
                skipped.push(module);
                continue;
            }
            let name = format!("pcdd/specs/{module}.md");
            // A file PCDD cannot read is that file's problem; it must not hide the others.
            let Ok(text) = load(project, &name) else {
                problems.push(unreadable(&name));
                continue;
            };
            let found = read_module(&patterns, &module, &text, &name, &mut problems);
            if found.lines > LIMIT {
                warnings.push(json!({"file": name, "warning": "oversized", "detail": found.lines.to_string()}));
            }
            specs.push(found.summary.clone());
            known.push((module, name, found));
        },
    }
    let changes = if known.is_empty() { Vec::new() } else { listing(project, "pcdd/changes").unwrap_or_default() };
    let mut texts = BTreeMap::new();
    for change in changes {
        let name = format!("pcdd/changes/{change}.md");
        let text = load(project, &name).ok(); // "pcdd status" already lists documents it cannot read.
        if let Some(text) = &text {
            // Only the specs of a change state what holds; its log and evidence are history. A document
            // with its own headings keeps its specs above the tasks.
            let lines = prose(text);
            let above = text.split("\n## Tasks").next().unwrap_or_default();
            let specs = section(&sections(&patterns, &lines), "Specs").cloned().unwrap_or_else(|| prose(above)).join("\n");
            for (module, _, found) in &known {
                let mut missing: Vec<String> = references(&patterns, &specs, module).difference(&found.ids).cloned().collect();
                missing.sort_by_key(|rule| rule[1..].parse::<u64>().unwrap_or(u64::MAX));
                for rule in missing {
                    problems.push(json!({"file": name, "problem": "broken_reference", "detail": format!("{module} {rule}")}));
                }
            }
        }
        texts.insert(change, text);
    }
    // A project that keeps no change documents has nothing to compare an origin with.
    for (_, name, found) in known.iter().filter(|_| !texts.is_empty()) {
        for (rule, change, id) in &found.origins {
            let exists = match texts.get(change) {
                Some(Some(text)) => has_id(text, id),
                Some(None) => true,
                // "decision D2" is free text unless a change is called that; a spec ID names its change.
                None => !id.starts_with('S'),
            };
            if !exists {
                warnings.push(json!({"file": name, "warning": "unknown_origin", "detail": format!("{rule}: {change} {id}")}));
            }
        }
    }
    json!({"specs": specs, "problems": problems, "warnings": warnings, "skipped": skipped})
}
