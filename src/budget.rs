//! How many test lines a change adds for the code it adds, and the project's limit on that.
use crate::checks::{ignores_case, strings, valid_settings, Matcher, DEFAULT_IGNORE};
use crate::git::{command, Git};
use crate::json::{dumps, loads, truthy, Style};
use crate::sys::{at, conflict, decode_name, native, now, realpath, replace, shown, stamp, Res};
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;

const MAX_RATIO: f64 = 1.0;
const FREE_LINES: f64 = 100.0;
const SHOWN_FILES: usize = 10;
/// Text that is not code: it must not make room for more tests, nor use it as a fixture.
const NOT_CODE: &str = r"(?i)(?:^|/)(?:\.pcdd|__snapshots__)/|\.(?:md|mdx|markdown|rst|adoc|txt|json|jsonl|ipynb|csv|tsv|xml|svg|snap|ambr|map|lock|lockb|lockfile|resolved|sum|lock\.hcl)$|(?:^|/)(?:pnpm-lock|package-lock|npm-shrinkwrap)[^/]*$";

/// How many times each line appears.
type Lines = HashMap<Vec<u8>, i64>;

/// Where "pcdd tests --allow" keeps the reason to pass the limit; None without Git.
pub fn exception_path(git: &Git) -> Option<PathBuf> {
    git.layout.as_ref().map(|layout| layout.git_dir.join("pcdd-tests.json"))
}

/// The blob of each file of the last commit, relative to the project; links and submodules are left out.
fn committed(git: &Git) -> Res<BTreeMap<String, String>> {
    let Some(output) = git.run(&["ls-tree", "-r", "-z", "HEAD"]) else {
        return conflict("Git could not list the changed files");
    };
    let mut found = BTreeMap::new();
    for entry in output.split(|byte| *byte == 0) {
        let Some(tab) = entry.iter().position(|byte| *byte == b'\t') else { continue };
        let about = String::from_utf8_lossy(&entry[..tab]);
        if let [mode, _, blob] = about.split(' ').collect::<Vec<_>>()[..] {
            if mode == "100644" || mode == "100755" {
                found.insert(decode_name(&entry[tab + 1..]), blob.to_owned());
            }
        }
    }
    Ok(found)
}

/// Content of each blob, from one call.
fn blobs(git: &Git, wanted: &BTreeSet<&String>) -> Res<HashMap<String, Vec<u8>>> {
    let mut found = HashMap::new();
    if wanted.is_empty() {
        return Ok(found);
    }
    let asked: String = wanted.iter().map(|blob| format!("{blob}\n")).collect();
    let mut process = command(&git.root, &["cat-file", "--batch"]);
    let output = process.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().and_then(|mut child| {
        let mut input = child.stdin.take().expect("it was asked for");
        // Apart, because Git starts to answer before it has read everything.
        let writer = std::thread::spawn(move || input.write_all(asked.as_bytes()));
        let output = child.wait_with_output();
        let _ = writer.join();
        output
    });
    let output = output.map(|output| output.stdout).unwrap_or_default();
    let mut rest = &output[..];
    for blob in wanted {
        let end = rest.iter().position(|byte| *byte == b'\n').unwrap_or(0);
        let about = String::from_utf8_lossy(&rest[..end]).into_owned();
        let size = match about.split(' ').collect::<Vec<_>>()[..] {
            [_, _, size] => size.parse().ok(),
            _ => None, // For example, a partial clone without network.
        };
        let Some(content) = size.and_then(|size: usize| rest.get(end + 1..end + 1 + size)) else {
            return conflict("Git could not read the last commit");
        };
        found.insert((*blob).clone(), content.to_vec());
        rest = rest.get(end + content.len() + 2..).unwrap_or_default();
    }
    Ok(found)
}

fn on_disk(path: &Path) -> Res<Vec<u8>> {
    if path.is_symlink() || !path.is_file() { Ok(Vec::new()) } else { at(std::fs::read(path), path) }
}

fn code_lines(content: &[u8]) -> Lines {
    let mut lines = Lines::new();
    if content[..content.len().min(8000)].contains(&0) {
        return lines;
    }
    let blank = |byte: &u8| matches!(byte, b' ' | b'\t' | 0x0b | 0x0c);
    for line in content.split(|byte| matches!(byte, b'\n' | b'\r')) {
        if let (Some(start), Some(end)) = (line.iter().position(|byte| !blank(byte)), line.iter().rposition(|byte| !blank(byte))) {
            *lines.entry(line[start..=end].to_vec()).or_default() += 1;
        }
    }
    lines
}

/// The settings that have a limit: the current ones and those of the last commit. A change has to fit
/// in both, so nothing it does to the configuration loosens the limit it had.
fn settings_in_force(git: &Git, config: &Value) -> Vec<Value> {
    let limited = |config: &Value| config.get("tests").is_some_and(truthy);
    let mut found: Vec<Value> = Some(config.clone()).filter(limited).into_iter().collect();
    let old = git.run(&["show", "HEAD:./.pcdd/config.json"]).and_then(|data| loads(&data).ok());
    if let Some(old) = old.filter(|old| valid_settings(old) && limited(old) && !found.contains(old)) {
        found.push(old);
    }
    found
}

/// The exception recorded for this project on this commit.
fn allowance(git: &Git) -> Option<(Map<String, Value>, String)> {
    let data = loads(&std::fs::read(exception_path(git)?).ok()?).ok()?;
    let mine = data.get("head")?.as_str() == git.head().as_deref() && data["root"] == json!(shown(&realpath(&git.root)));
    if mine { Some((data["lines"].as_object()?.clone(), data["note"].as_str()?.to_owned())) } else { None }
}

/// Names that a rename of only their case left behind: the disk still opens the new file by them.
fn replaced_by_case(git: &Git, changed: &[String], untracked: &BTreeSet<String>) -> Res<BTreeSet<String>> {
    let mut same: HashMap<String, usize> = HashMap::new();
    for name in changed {
        *same.entry(name.to_lowercase()).or_default() += 1;
    }
    let twice: Vec<&String> = changed.iter().filter(|name| same[&name.to_lowercase()] > 1).collect();
    if twice.is_empty() {
        return Ok(BTreeSet::new());
    }
    let kept = git.list(&["ls-files", "-z", "--cached"])?;
    Ok(twice.into_iter().filter(|name| !kept.contains(*name) && !untracked.contains(*name)).cloned().collect())
}

struct Measure {
    setting: String,
    tests: i64,
    code: i64,
    limit: i64,
    files: Vec<(i64, String)>,
}

impl Measure {
    fn over(&self) -> bool {
        self.tests > self.limit
    }

    fn report(&self, state: &str, note: Option<&str>) -> Value {
        let files: Vec<Value> = self.files.iter().map(|(lines, path)| json!({"path": path, "lines": lines})).collect();
        json!({"state": state, "test_lines": self.tests, "code_lines": self.code, "limit": self.limit, "files": files, "note": note})
    }
}

fn total(lines: &Lines) -> i64 {
    lines.values().sum()
}

fn measure(config: &Value, states: &[(String, Lines, Lines)], ignore_case: bool) -> Measure {
    let rule = &config["tests"];
    let is_test = Matcher::new(strings(rule.get("files")).unwrap_or_default(), ignore_case);
    let ignore = config.get("gate_ignore").map_or(DEFAULT_IGNORE.to_vec(), |ignore| strings(Some(ignore)).unwrap_or_default());
    let ignored = Matcher::new(ignore, false);
    let (mut code, mut files, mut tests): (HashMap<&Vec<u8>, i64>, _, _) = (HashMap::new(), Vec::new(), 0);
    for (name, was, now) in states.iter().filter(|(name, _, _)| !ignored.matches(name)) {
        if is_test.matches(name) {
            let net = total(now) - total(was);
            tests += net;
            if net > 0 {
                files.push((net, name.clone()));
            }
            continue;
        }
        for (lines, sign) in [(was, -1), (now, 1)] {
            for (line, count) in lines {
                *code.entry(line).or_default() += sign * count;
            }
        }
    }
    let code: i64 = code.values().filter(|count| **count > 0).sum();
    let number = |name: &str, other: f64| rule.get(name).and_then(Value::as_f64).unwrap_or(other);
    // Rounded first: 0.29 * 100 is a little less than 29.
    let limit = number("free_lines", FREE_LINES) + number("max_ratio", MAX_RATIO) * code as f64;
    let limit = ((limit * 1e6).round() / 1e6) as i64;
    files.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    files.truncate(SHOWN_FILES);
    // An exception is for the figure of one setting: another one may call different files tests.
    let sorted: BTreeMap<String, Value> = rule.as_object().cloned().unwrap_or_default().into_iter().collect();
    let setting = dumps(&json!([sorted, config.get("gate_ignore")]), Style::Spaced, true);
    Measure { setting, tests, code, limit, files }
}

/// The change under each of the settings in force; empty when there is nothing to measure.
///
/// Lines are compared over the whole change, so moving code or tests between files adds nothing.
fn measures(git: &Git, config: &Value) -> Res<Vec<Measure>> {
    // In a merge, what differs from the last commit is mostly the other branch, measured when it was written.
    let merging = git.layout.as_ref().is_none_or(|layout| layout.git_dir.join("MERGE_HEAD").exists());
    if merging || git.head().is_none() {
        return Ok(Vec::new());
    }
    let rules = settings_in_force(git, config);
    if rules.is_empty() {
        return Ok(Vec::new());
    }
    let mut listed = git.list(&["diff", "--name-only", "-z", "--no-renames", "--relative", "--ignore-submodules=all", "HEAD", "--"])?;
    listed.extend(git.list(&["diff", "--cached", "--name-only", "-z", "--no-renames", "--relative", "--ignore-submodules=all", "HEAD", "--"])?);
    let untracked = git.list(&["ls-files", "-z", "--others", "--exclude-standard"])?;
    listed.extend(untracked.iter().cloned());
    let ignore_case = ignores_case(git);
    let not_code = Regex::new(NOT_CODE).expect("a valid pattern");
    let changed: Vec<String> = listed.into_iter().filter(|name| !not_code.is_match(name)).collect();
    let gone = if ignore_case { replaced_by_case(git, &changed, &untracked)? } else { BTreeSet::new() };
    let before = if changed.is_empty() { BTreeMap::new() } else { committed(git)? };
    let contents = blobs(git, &changed.iter().filter_map(|name| before.get(name)).collect())?;
    let mut states = Vec::new();
    for name in changed {
        let was = before.get(&name).map(|blob| code_lines(&contents[blob])).unwrap_or_default();
        let now = if gone.contains(&name) { Lines::new() } else { code_lines(&on_disk(&git.root.join(native(&name)))?) };
        states.push((name, was, now));
    }
    Ok(rules.iter().map(|rule| measure(rule, &states, ignore_case)).collect())
}

/// The first of those that pass their limit by the most lines.
fn worst<'a>(found: &[&'a Measure]) -> Option<&'a Measure> {
    found.iter().rev().copied().max_by_key(|item| item.tests - item.limit)
}

fn state(git: &Git, found: &[Measure]) -> Value {
    let over: Vec<&Measure> = found.iter().filter(|item| item.over()).collect();
    let (lines, note) = if over.is_empty() { None } else { allowance(git) }.unwrap_or_default();
    let refused: Vec<&Measure> = over.iter().copied()
        .filter(|item| lines.get(&item.setting).and_then(Value::as_i64).is_none_or(|lines| item.tests > lines)).collect();
    if let Some(item) = worst(&refused) {
        item.report("over", None)
    } else if let Some(item) = worst(&over) {
        item.report("allowed", Some(&note))
    } else if let Some(item) = worst(&found.iter().collect::<Vec<_>>()) {
        item.report("within", None)
    } else {
        json!({"state": "none", "test_lines": 0, "code_lines": 0, "limit": null, "files": [], "note": null})
    }
}

/// none: nothing to measure. within or over the limit. allowed: over it, with a recorded reason.
pub fn budget_state(git: &Git, config: &Value) -> Res<Value> {
    Ok(state(git, &measures(git, config)?))
}

/// Records why this change may pass the limit, up to the lines it has now.
pub fn allow(git: &Git, config: &Value, note: &str) -> Res<Value> {
    let note = note.split_whitespace().collect::<Vec<_>>().join(" ");
    if note.is_empty() {
        return conflict("An exception needs a reason");
    }
    let found = measures(git, config)?;
    let mut report = state(git, &found);
    let path = exception_path(git).filter(|_| matches!(report["state"].as_str(), Some("over" | "allowed")));
    let Some(path) = path else {
        return conflict("The tests are within the limit; there is nothing to allow");
    };
    let lines: Map<String, Value> = found.iter().map(|item| (item.setting.clone(), json!(item.tests))).collect();
    let data = json!({"at": stamp(now()), "note": note, "lines": lines, "head": git.head(), "root": shown(&realpath(&git.root))});
    crate::project::interrupts::check()?;
    replace(&path, ".pcdd-tests-", dumps(&data, Style::Spaced, true).as_bytes(), false)?;
    report["state"] = json!("allowed");
    report["note"] = json!(note);
    Ok(report)
}
